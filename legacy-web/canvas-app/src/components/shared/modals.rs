//! Ports of `shared/modals/*` (backdrop, body, base/danger modal, close
//! button, confirmation modal) and the button primitives
//! (`settings/brand-button.tsx`, `shared/buttons/modal-button.tsx`).

use leptos::prelude::*;
use wasm_bindgen::JsCast;

use super::portal::Portal;
use crate::cn;
use crate::i18n::t;
use crate::icons::MODAL_CLOSE;
use crate::utils::classes::{form_control_button, modal_title};

#[component]
pub fn ModalBackdrop(
    #[prop(optional)] on_close: Option<Callback<()>>,
    #[prop(default = true)] close_on_escape: bool,
    #[prop(default = true)] close_on_backdrop_click: bool,
    #[prop(optional)] elevated: bool,
    #[prop(optional, into)] aria_label: Option<String>,
    children: ChildrenFn,
) -> impl IntoView {
    if close_on_escape {
        let handler = wasm_bindgen::closure::Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(move |e: web_sys::KeyboardEvent| {
            if e.key() == "Escape" {
                if let Some(cb) = on_close {
                    cb.run(());
                }
            }
        });
        let window = web_sys::window().unwrap();
        let _ = window.add_event_listener_with_callback("keydown", handler.as_ref().unchecked_ref());
        let keep = send_wrapper::SendWrapper::new(handler);
        on_cleanup(move || {
            let _ = web_sys::window()
                .unwrap()
                .remove_event_listener_with_callback("keydown", keep.as_ref().unchecked_ref());
        });
    }
    let z = if elevated { "z-[70]" } else { "z-60" };
    view! {
        <Portal>
            <div role="dialog" aria-modal="true" aria-label=aria_label.clone() class=format!("fixed inset-0 flex items-center justify-center {z}")>
                <div
                    on:click=move |e: web_sys::MouseEvent| {
                        if !close_on_backdrop_click {
                            return;
                        }
                        if e.target() == e.current_target() {
                            if let Some(cb) = on_close {
                                cb.run(());
                            }
                        }
                    }
                    class="fixed inset-0 bg-black opacity-60"
                ></div>
                <div class="relative">{children()}</div>
            </div>
        </Portal>
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModalWidth {
    #[default]
    Sm,
    Md,
    Lg,
    Xl,
}

pub fn modal_width_class(w: ModalWidth) -> &'static str {
    match w {
        ModalWidth::Sm => "w-96",
        ModalWidth::Md => "w-130",
        ModalWidth::Lg => "w-160",
        ModalWidth::Xl => "w-180",
    }
}

pub const MODAL_MAX_WIDTH_VIEWPORT: &str = "max-w-[90vw]";

#[component]
pub fn ModalBody(
    #[prop(optional, into)] test_id: Option<String>,
    #[prop(optional, into)] class: String,
    #[prop(optional)] width: ModalWidth,
    children: Children,
) -> impl IntoView {
    view! {
        <div
            data-testid=test_id
            class=cn!("bg-base-secondary flex flex-col gap-6 items-center p-6 rounded-xl", modal_width_class(width), class)
        >
            {children()}
        </div>
    }
}

#[component]
pub fn BaseModalTitle(#[prop(into)] title: Signal<String>, #[prop(optional, into)] id: Option<String>, #[prop(optional, into)] class: String) -> impl IntoView {
    view! { <span id=id class=cn!(modal_title(), class)>{move || title.get()}</span> }
}

#[component]
pub fn BaseModalDescription(children: Children) -> impl IntoView {
    view! { <span class="text-sm text-modal-muted">{children()}</span> }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrandVariant {
    Primary,
    Secondary,
    Tertiary,
    Danger,
    GhostDanger,
}

pub fn brand_button_class(variant: BrandVariant, has_start: bool, class: &str) -> String {
    cn!(
        form_control_button(),
        (variant == BrandVariant::Primary, "bg-primary text-[var(--oh-accent-foreground)] hover:opacity-80 disabled:bg-interactive-hover disabled:text-muted disabled:opacity-100"),
        (variant == BrandVariant::Secondary, "border border-border bg-base-secondary text-contrast hover:bg-surface-raised"),
        (variant == BrandVariant::Tertiary, "bg-interactive-hover text-contrast hover:opacity-80"),
        (variant == BrandVariant::Danger, "bg-red-600 text-white hover:bg-red-700"),
        (variant == BrandVariant::GhostDanger, "h-auto min-h-0 bg-transparent px-0 text-red-600 underline hover:text-red-700 hover:no-underline font-normal"),
        (has_start, "flex items-center justify-center gap-2"),
        class
    )
}

#[component]
pub fn BrandButton(
    variant: BrandVariant,
    #[prop(default = "button")] r#type: &'static str,
    #[prop(optional, into)] test_id: Option<String>,
    #[prop(optional, into)] name: Option<String>,
    #[prop(optional, into)] is_disabled: Signal<bool>,
    #[prop(optional, into)] class: Signal<String>,
    #[prop(optional)] on_click: Option<Callback<web_sys::MouseEvent>>,
    #[prop(optional)] start_content: Option<AnyView>,
    #[prop(optional, into)] aria_label: Option<String>,
    #[prop(optional, into)] aria_busy: Option<Signal<bool>>,
    #[prop(optional, into)] aria_haspopup: Option<String>,
    #[prop(optional, into)] aria_expanded: Option<Signal<bool>>,
    #[prop(optional)] node_ref: Option<NodeRef<leptos::html::Button>>,
    children: Children,
) -> impl IntoView {
    let has_start = start_content.is_some();
    let node_ref = node_ref.unwrap_or_default();
    view! {
        <button
            node_ref=node_ref
            name=name
            data-testid=test_id
            disabled=move || is_disabled.get()
            type=r#type
            on:click=move |e| {
                if let Some(cb) = on_click {
                    cb.run(e);
                }
            }
            aria-label=aria_label
            aria-busy=move || aria_busy.map(|b| b.get().to_string())
            aria-haspopup=aria_haspopup
            aria-expanded=move || aria_expanded.map(|b| b.get().to_string())
            class=move || brand_button_class(variant, has_start, &class.get())
        >
            {start_content}
            {children()}
        </button>
    }
}

#[component]
pub fn ModalButton(
    #[prop(into)] text: Signal<String>,
    #[prop(into)] class: String,
    #[prop(optional)] text_like: bool,
    #[prop(optional)] on_click: Option<Callback<()>>,
    #[prop(optional, into)] test_id: Option<String>,
    #[prop(optional)] icon: Option<AnyView>,
    #[prop(optional)] submit: bool,
    #[prop(optional, into)] disabled: Signal<bool>,
    #[prop(optional, into)] intent: Option<String>,
) -> impl IntoView {
    let has_icon = icon.is_some();
    view! {
        <button
            data-testid=test_id
            type=if submit { "submit" } else { "button" }
            disabled=move || disabled.get()
            on:click=move |_| {
                if let Some(cb) = on_click {
                    cb.run(());
                }
            }
            class=move || crate::clsx!(
                (!text_like, "text-sm font-normal py-2.5 rounded-sm"),
                (text_like, "text-xs leading-4 font-normal"),
                (has_icon, "flex items-center justify-center gap-2"),
                (disabled.get(), "opacity-50 cursor-not-allowed"),
                class.clone()
            )
            name=intent.as_ref().map(|_| "intent")
            value=intent.clone()
        >
            {icon}
            {move || text.get()}
        </button>
    }
}

#[component]
pub fn ModalCloseButton(
    on_close: Callback<()>,
    #[prop(optional, into)] test_id: Option<String>,
    #[prop(optional, into)] class: String,
    #[prop(optional, into)] disabled: Signal<bool>,
) -> impl IntoView {
    view! {
        <button
            type="button"
            data-testid=test_id
            on:click=move |_| on_close.run(())
            disabled=move || disabled.get()
            aria-label=move || t("BUTTON$CLOSE")
            class=cn!(
                "absolute right-4 top-4 z-10 flex cursor-pointer items-center justify-center rounded-sm border-0 bg-transparent p-1 text-tertiary-alt transition-colors hover:bg-surface-raised hover:text-contrast disabled:cursor-not-allowed disabled:opacity-50",
                class
            )
        >
            {MODAL_CLOSE.view_with(crate::icons::SvgProps {
                class: "size-4".into(),
                attrs: vec![("aria-hidden".into(), "true".into())],
                ..Default::default()
            })}
        </button>
    }
}

/// Generic "confirm / cancel" layout used by the conversation modals.
#[component]
pub fn ConfirmModalLayout(
    #[prop(into)] title: Signal<String>,
    description: ViewFn,
    #[prop(into)] confirm_label: Signal<String>,
    on_confirm: Callback<()>,
    on_cancel: Callback<()>,
    #[prop(optional)] test_ids_as_test_id: bool,
) -> impl IntoView {
    let _ = test_ids_as_test_id;
    let description = StoredValue::new(description);
    view! {
        <ModalBackdrop on_close=on_cancel>
            <ModalBody class="items-start border border-border">
                <div class="flex flex-col gap-2">
                    <BaseModalTitle title=title />
                    <BaseModalDescription>{description.with_value(|d| d.run())}</BaseModalDescription>
                </div>
                <div class="flex justify-end gap-2 w-full" on:click=|e: web_sys::MouseEvent| e.stop_propagation()>
                    <BrandButton variant=BrandVariant::Secondary test_id="cancel-button" on_click=Callback::new(move |_| on_cancel.run(()))>
                        {move || t("BUTTON$CANCEL")}
                    </BrandButton>
                    <BrandButton variant=BrandVariant::Primary test_id="confirm-button" on_click=Callback::new(move |_| on_confirm.run(()))>
                        {move || confirm_label.get()}
                    </BrandButton>
                </div>
            </ModalBody>
        </ModalBackdrop>
    }
}

/// Renders `<Trans>` parts with `<title>` → `<span class="text-contrast">`.
pub fn render_trans_title(parts: Vec<crate::i18n::TransPart>) -> AnyView {
    parts
        .into_iter()
        .map(|p| match p {
            crate::i18n::TransPart::Text(t) => t.into_any(),
            crate::i18n::TransPart::Tag { children, .. } => {
                view! { <span class="text-contrast">{crate::i18n::trans_text(&children)}</span> }.into_any()
            }
        })
        .collect_view()
        .into_any()
}
