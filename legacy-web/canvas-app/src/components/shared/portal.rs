//! Portals that mount children directly into the target (like React's
//! `createPortal` / react-aria's `OverlayContainer`) — no wrapper element.

use leptos::prelude::*;
use send_wrapper::SendWrapper;
use wasm_bindgen::JsCast;

/// Where to mount: `document.body` (default) or an element id.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum PortalTarget {
    #[default]
    Body,
    Id(&'static str),
}

fn resolve(target: &PortalTarget) -> Option<web_sys::HtmlElement> {
    let doc = web_sys::window()?.document()?;
    match target {
        PortalTarget::Body => doc.body(),
        PortalTarget::Id(id) => doc
            .get_element_by_id(id)
            .and_then(|e| e.dyn_into::<web_sys::HtmlElement>().ok())
            .or_else(|| doc.body()),
    }
}

#[component]
pub fn Portal(
    #[prop(optional)] target: PortalTarget,
    children: ChildrenFn,
) -> impl IntoView {
    Effect::new(move |_| {
        let Some(parent) = resolve(&target) else { return };
        let children = children.clone();
        let handle = leptos::mount::mount_to(parent, move || untrack(|| children()));
        let handle = SendWrapper::new(handle);
        Owner::on_cleanup(move || drop(handle.take()));
    });
}
