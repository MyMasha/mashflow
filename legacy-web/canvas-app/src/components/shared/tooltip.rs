//! `StyledTooltip` — port of the HeroUI `Tooltip` as configured by
//! `components/shared/buttons/styled-tooltip.tsx`. Classes are the exact
//! output of HeroUI's `popover` slots (radius md / size md / shadow sm) merged
//! with the StyledTooltip classes; positioning follows react-aria; the
//! `scaleSpring` enter/exit motion is reproduced with the Web Animations API.

use leptos::ev;
use leptos::html::Div;
use leptos::prelude::*;
use leptos::tachys::html::event::on;
use send_wrapper::SendWrapper;
use wasm_bindgen::JsCast;

use super::overlay_position::{calculate_position, Placement, Rect};
use super::portal::Portal;
use crate::utils::timers;

pub const TOOLTIP_BASE_CLASS: &str = "z-0 relative bg-transparent [transform-origin:var(--trigger-anchor-point)] before:content-[''] before:hidden before:z-[-1] before:absolute before:rotate-45 before:w-2.5 before:h-2.5 before:rounded-sm data-[arrow=true]:before:block data-[placement=top]:before:-bottom-[calc(theme(spacing.5)/4_-_1.5px)] data-[placement=top]:before:left-1/2 data-[placement=top]:before:-translate-x-1/2 data-[placement=top-start]:before:-bottom-[calc(theme(spacing.5)/4_-_1.5px)] data-[placement=top-start]:before:left-3 data-[placement=top-end]:before:-bottom-[calc(theme(spacing.5)/4_-_1.5px)] data-[placement=top-end]:before:right-3 data-[placement=bottom]:before:-top-[calc(theme(spacing.5)/4_-_1.5px)] data-[placement=bottom]:before:left-1/2 data-[placement=bottom]:before:-translate-x-1/2 data-[placement=bottom-start]:before:-top-[calc(theme(spacing.5)/4_-_1.5px)] data-[placement=bottom-start]:before:left-3 data-[placement=bottom-end]:before:-top-[calc(theme(spacing.5)/4_-_1.5px)] data-[placement=bottom-end]:before:right-3 data-[placement=left]:before:-right-[calc(theme(spacing.5)/4_-_2px)] data-[placement=left]:before:top-1/2 data-[placement=left]:before:-translate-y-1/2 data-[placement=left-start]:before:-right-[calc(theme(spacing.5)/4_-_3px)] data-[placement=left-start]:before:top-1/4 data-[placement=left-end]:before:-right-[calc(theme(spacing.5)/4_-_3px)] data-[placement=left-end]:before:bottom-1/4 data-[placement=right]:before:-left-[calc(theme(spacing.5)/4_-_2px)] data-[placement=right]:before:top-1/2 data-[placement=right]:before:-translate-y-1/2 data-[placement=right-start]:before:-left-[calc(theme(spacing.5)/4_-_3px)] data-[placement=right-start]:before:top-1/4 data-[placement=right-end]:before:-left-[calc(theme(spacing.5)/4_-_3px)] data-[placement=right-end]:before:bottom-1/4 outline-solid outline-transparent data-[focus-visible=true]:z-10 data-[focus-visible=true]:outline-2 data-[focus-visible=true]:outline-focus data-[focus-visible=true]:outline-offset-2 before:bg-content1 before:shadow-small";

/// HeroUI content slot for StyledTooltip without a `tooltipClassName`.
pub const TOOLTIP_CONTENT_CLASS: &str = "w-full inline-flex flex-col items-center justify-center subpixel-antialiased outline-solid outline-transparent box-border z-[9999] rounded-md px-2 py-1 text-xs font-medium shadow-md !bg-contrast !text-contrast-foreground bg-contrast text-contrast-foreground";

/// The content slot's own (pre-merge) base classes.
const CONTENT_SLOT_PREFIX: &str = "w-full inline-flex flex-col items-center justify-center subpixel-antialiased outline-solid outline-transparent box-border";

/// Content class for a given `tooltipClassName` (HeroUI tv + twMerge).
pub fn tooltip_content_class(extra: Option<&str>) -> String {
    match extra.filter(|e| !e.is_empty()) {
        None => TOOLTIP_CONTENT_CLASS.to_string(),
        Some(extra) => {
            let content = crate::cn!(
                "z-[9999] rounded-md px-2 py-1 text-xs font-medium shadow-md",
                "!bg-contrast !text-contrast-foreground",
                extra
            );
            let class_name = crate::cn!("bg-contrast text-contrast-foreground", extra);
            crate::cn!(CONTENT_SLOT_PREFIX, crate::cn!(content, class_name))
        }
    }
}

/// `getTransformOrigins(placement)` → CSS `transform-origin`.
fn transform_origin(placement: &str) -> &'static str {
    match placement {
        "top" => "50% 100% 0px",
        "bottom" => "50% 0% 0px",
        "left" => "100% 50% 0px",
        "right" => "0% 50% 0px",
        "top-start" => "0% 100% 0px",
        "top-end" => "100% 100% 0px",
        "bottom-start" => "0% 0% 0px",
        "bottom-end" => "100% 0% 0px",
        "left-start" => "100% 0% 0px",
        "left-end" => "100% 100% 0px",
        "right-start" => "0% 0% 0px",
        "right-end" => "0% 100% 0px",
        _ => "50% 50% 0px",
    }
}

fn animate(el: &web_sys::Element, from: (&str, f64), to: (&str, f64), duration: f64, easing: &str) {
    let keyframes = js_sys::Array::new();
    for (transform, opacity) in [from, to] {
        let frame = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&frame, &"transform".into(), &transform.into());
        let _ = js_sys::Reflect::set(&frame, &"opacity".into(), &opacity.into());
        keyframes.push(&frame);
    }
    let opts = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&opts, &"duration".into(), &duration.into());
    let _ = js_sys::Reflect::set(&opts, &"easing".into(), &easing.into());
    let _ = js_sys::Reflect::set(&opts, &"fill".into(), &"forwards".into());
    if let Ok(f) = js_sys::Reflect::get(el, &"animate".into()) {
        if let Ok(f) = f.dyn_into::<js_sys::Function>() {
            let _ = f.call2(el, &keyframes, &opts);
        }
    }
}

/// HeroUI content class for the conversation-panel hover preview tooltip.
pub const PANEL_PREVIEW_CONTENT_CLASS: &str = "z-10 w-full inline-flex flex-col items-center justify-center subpixel-antialiased outline-solid outline-transparent box-border text-small max-w-none overflow-visible rounded-xl border border-border bg-base-secondary p-0 text-contrast shadow-xl";
/// HeroUI content class for the compact (collapsed rail) conversation preview.
pub const COMPACT_PREVIEW_CONTENT_CLASS: &str = "z-10 w-full inline-flex flex-col items-center justify-center subpixel-antialiased outline-solid outline-transparent box-border text-small rounded-medium bg-surface text-contrast border border-border-subtle shadow-xl p-0";

/// `StyledTooltip` — HeroUI tooltip with the app's contrast styling.
#[component]
pub fn StyledTooltip(
    #[prop(into)] content: ViewFn,
    #[prop(optional, into)] tooltip_class: Option<String>,
    #[prop(default = "right")] placement: &'static str,
    #[prop(optional)] show_arrow: bool,
    #[prop(default = 100)] close_delay: i32,
    #[prop(default = 7.0)] offset: f64,
    #[prop(default = true)] should_flip: bool,
    #[prop(optional, into)] is_open: Option<Signal<bool>>,
    #[prop(optional, into)] is_disabled: Signal<bool>,
    children: Children,
) -> impl IntoView {
    view! {
        <HeroTooltip
            content=content
            content_class=tooltip_content_class(tooltip_class.as_deref())
            placement=placement
            show_arrow=show_arrow
            close_delay=close_delay
            offset=offset
            should_flip=should_flip
            is_open=is_open
            is_disabled=is_disabled
        >
            {children()}
        </HeroTooltip>
    }
}

/// HeroUI `Tooltip`. The trigger is `children`; hover/focus handlers are
/// attached to its root element (like `cloneElement(child, triggerProps)`).
#[component]
pub fn HeroTooltip(
    #[prop(into)] content: ViewFn,
    /// Final (merged) content-slot class.
    #[prop(into)] content_class: String,
    #[prop(default = "top")] placement: &'static str,
    /// Open delay in ms (`delay`).
    #[prop(default = 0)] delay: i32,
    #[prop(optional)] show_arrow: bool,
    #[prop(default = 500)] close_delay: i32,
    #[prop(default = 7.0)] offset: f64,
    #[prop(default = true)] should_flip: bool,
    #[prop(default = None)] is_open: Option<Signal<bool>>,
    #[prop(optional, into)] is_disabled: Signal<bool>,
    children: Children,
) -> impl IntoView {
    let open = RwSignal::new(false);
    let open_timer = StoredValue::new(None::<i32>);
    let trigger_el: StoredValue<Option<SendWrapper<web_sys::Element>>, LocalStorage> = StoredValue::new_local(None);
    let close_timer = StoredValue::new(None::<i32>);
    let id = format!("tooltip-{}", uuid::Uuid::new_v4().simple());
    let visible = Memo::new(move |_| {
        let controlled = is_open.map(|s| s.get());
        controlled.unwrap_or_else(|| open.get()) && !is_disabled.get()
    });

    let cancel_close = move || {
        if let Some(t) = close_timer.get_value() {
            timers::clear_timeout(t);
            close_timer.set_value(None);
        }
        if let Some(t) = open_timer.get_value() {
            timers::clear_timeout(t);
            open_timer.set_value(None);
        }
    };
    let on_enter = move |e: web_sys::MouseEvent| {
        if let Some(t) = e.current_target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) {
            trigger_el.set_value(Some(SendWrapper::new(t)));
        }
        cancel_close();
        if delay > 0 && !open.get_untracked() {
            let h = timers::set_timeout(delay, move || {
                let _ = open.try_set(true);
            });
            open_timer.set_value(Some(h));
        } else {
            open.set(true);
        }
    };
    let on_leave = move |_: web_sys::MouseEvent| {
        cancel_close();
        let h = timers::set_timeout(close_delay, move || {
            let _ = open.try_set(false);
        });
        close_timer.set_value(Some(h));
    };
    let on_focus = move |e: web_sys::FocusEvent| {
        let Some(t) = e.current_target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) else { return };
        // react-aria only opens tooltips for keyboard focus.
        if t.matches(":focus-visible").unwrap_or(false) {
            trigger_el.set_value(Some(SendWrapper::new(t)));
            cancel_close();
            open.set(true);
        }
    };
    let on_blur = move |_: web_sys::FocusEvent| {
        cancel_close();
        open.set(false);
    };
    let on_pointer_down = move |_: web_sys::PointerEvent| {
        cancel_close();
        open.set(false);
    };

    let described_by = id.clone();
    let trigger = children().add_any_attr((
        on(ev::mouseenter, on_enter),
        on(ev::mouseleave, on_leave),
        on(ev::focusin, on_focus),
        on(ev::focusout, on_blur),
        on(ev::pointerdown, on_pointer_down),
        leptos::attr::custom::custom_attribute("aria-describedby", move || visible.get().then(|| described_by.clone())),
    ));

    let overlay_ref = NodeRef::<Div>::new();
    let inner_ref = NodeRef::<Div>::new();
    let position = RwSignal::new(None::<(f64, f64, String)>);

    // Measure + position once the overlay is in the DOM.
    Effect::new(move |_| {
        let Some(overlay) = overlay_ref.get() else {
            position.set(None);
            return;
        };
        let Some(trigger) = trigger_el.get_value() else { return };
        let overlay: web_sys::HtmlElement = overlay.unchecked_into();
        let rect = overlay.get_bounding_client_rect();
        let pos = calculate_position(
            Rect::from_dom(&trigger.get_bounding_client_rect()),
            rect.width(),
            rect.height(),
            Placement::parse(placement),
            if show_arrow { offset + 3.0 } else { offset },
            0.0,
            should_flip,
            12.0,
        );
        let window = web_sys::window().unwrap();
        let sx = window.scroll_x().unwrap_or(0.0);
        let sy = window.scroll_y().unwrap_or(0.0);
        position.set(Some((pos.left + sx, pos.top + sy, pos.placement.as_string())));
        if let Some(inner) = inner_ref.get_untracked() {
            let inner: web_sys::Element = inner.unchecked_into();
            animate(&inner, ("scale(0.85)", 0.0), ("scale(1)", 1.0), 200.0, "cubic-bezier(0.25, 0.1, 0.25, 1)");
        }
    });

    let id_attr = StoredValue::new(id.clone());
    let content_class = StoredValue::new(content_class);
    let content = StoredValue::new(content);
    view! {
        {trigger}
        <Show when=move || visible.get()>
            <Portal>
                {
                    let id_attr = id_attr.get_value();
                    let content = content.get_value();
                    let content_class = content_class.get_value();
                    let placement_attr = move || position.get().map(|p| p.2).unwrap_or_else(|| placement.to_string());
                    view! {
                        <div
                            node_ref=overlay_ref
                            id=id_attr
                            style=move || match position.get() {
                                Some((l, t, _)) => format!("position: absolute; z-index: 100000; left: {l}px; top: {t}px;"),
                                None => "position: absolute; z-index: 100000; left: 0px; top: 0px; visibility: hidden;".to_string(),
                            }
                        >
                            <div
                                node_ref=inner_ref
                                role="tooltip"
                                data-slot="base"
                                data-open="true"
                                data-arrow=show_arrow.then_some("true")
                                data-placement=placement_attr
                                class=TOOLTIP_BASE_CLASS
                                style=move || format!("opacity: 0; transform: scale(0.85); transform-origin: {};", transform_origin(&placement_attr()))
                            >
                                <div
                                    data-slot="content"
                                    data-open="true"
                                    data-arrow=show_arrow.then_some("true")
                                    data-placement=placement_attr
                                    class=content_class.clone()
                                >
                                    {content.run()}
                                </div>
                            </div>
                        </div>
                    }
                }
            </Portal>
        </Show>
    }
}
