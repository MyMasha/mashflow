//! DOM hooks: ports of `use-click-outside-element.ts` and `use-close-on-escape.ts`.

use std::cell::RefCell;
use std::rc::Rc;

use leptos::prelude::*;
use send_wrapper::SendWrapper;
use wasm_bindgen::{closure::Closure, JsCast};

/// Calls `callback` for document clicks whose composed path does not include
/// the element returned by `target` (nor the optional `ignore` element).
pub fn use_click_outside(
    target: impl Fn() -> Option<web_sys::Element> + 'static,
    ignore: Option<Rc<dyn Fn() -> Option<web_sys::Element>>>,
    callback: impl Fn() + 'static,
) {
    let handler = Closure::<dyn FnMut(web_sys::MouseEvent)>::new(move |event: web_sys::MouseEvent| {
        let Some(el) = target() else { return };
        let path = event.composed_path();
        if path.includes(&el, 0) {
            return;
        }
        if let Some(ignore) = &ignore {
            if let Some(ig) = ignore() {
                if path.includes(&ig, 0) {
                    return;
                }
            }
        }
        callback();
    });
    let document = web_sys::window().unwrap().document().unwrap();
    let _ = document.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
    let keep = SendWrapper::new(handler);
    on_cleanup(move || {
        let document = web_sys::window().unwrap().document().unwrap();
        let _ = document.remove_event_listener_with_callback("click", keep.as_ref().unchecked_ref());
    });
}

/// Element getter for a `NodeRef`.
pub fn node_el<E>(node: NodeRef<E>) -> impl Fn() -> Option<web_sys::Element> + Clone + 'static
where
    E: leptos::html::ElementType + 'static,
    E::Output: JsCast + Clone + 'static,
{
    move || node.get_untracked().map(|n| n.unchecked_into::<web_sys::Element>())
}

// ── Escape layers ───────────────────────────────────────────────────────────

struct EscapeLayer {
    id: u64,
    close: Rc<dyn Fn()>,
}

thread_local! {
    static LAYERS: RefCell<Vec<EscapeLayer>> = const { RefCell::new(Vec::new()) };
    static LISTENER: RefCell<Option<Closure<dyn FnMut(web_sys::KeyboardEvent)>>> = const { RefCell::new(None) };
    static NEXT: RefCell<u64> = const { RefCell::new(0) };
}

fn ensure_listener(install: bool) {
    let document = web_sys::window().unwrap().document().unwrap();
    LISTENER.with(|l| {
        let mut l = l.borrow_mut();
        if install && l.is_none() {
            let cb = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(|event: web_sys::KeyboardEvent| {
                if event.key() != "Escape" || event.default_prevented() {
                    return;
                }
                let top = LAYERS.with(|layers| layers.borrow().last().map(|t| t.close.clone()));
                if let Some(close) = top {
                    event.prevent_default();
                    close();
                }
            });
            let _ = document.add_event_listener_with_callback("keydown", cb.as_ref().unchecked_ref());
            *l = Some(cb);
        } else if !install {
            if let Some(cb) = l.take() {
                let _ = document.remove_event_listener_with_callback("keydown", cb.as_ref().unchecked_ref());
            }
        }
    });
}

/// `useCloseOnEscape(isOpen, onClose, returnFocusRef)`.
pub fn use_close_on_escape(
    is_open: Signal<bool>,
    on_close: impl Fn() + 'static,
    return_focus: Option<Rc<dyn Fn() -> Option<web_sys::Element>>>,
) {
    let on_close: Rc<dyn Fn()> = Rc::new(on_close);
    let layer_id: StoredValue<Option<u64>> = StoredValue::new(None);
    let remove = move || {
        if let Some(id) = layer_id.get_value() {
            LAYERS.with(|layers| layers.borrow_mut().retain(|l| l.id != id));
            layer_id.set_value(None);
            if LAYERS.with(|layers| layers.borrow().is_empty()) {
                ensure_listener(false);
            }
        }
    };
    Effect::new(move |_| {
        let open = is_open.get();
        remove();
        if !open {
            return;
        }
        let id = NEXT.with(|n| {
            *n.borrow_mut() += 1;
            *n.borrow()
        });
        let on_close = on_close.clone();
        let return_focus = return_focus.clone();
        let close: Rc<dyn Fn()> = Rc::new(move || {
            on_close();
            if let Some(f) = &return_focus {
                if let Some(el) = f().and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok()) {
                    let _ = el.focus();
                }
            }
        });
        if LAYERS.with(|layers| layers.borrow().is_empty()) {
            ensure_listener(true);
        }
        LAYERS.with(|layers| layers.borrow_mut().push(EscapeLayer { id, close }));
        layer_id.set_value(Some(id));
    });
    on_cleanup(remove);
}
