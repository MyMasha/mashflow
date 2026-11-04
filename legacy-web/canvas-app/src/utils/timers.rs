//! `setTimeout` / `setInterval` / microtask helpers.

use wasm_bindgen::{closure::Closure, JsCast};

pub fn set_timeout(ms: i32, f: impl FnOnce() + 'static) -> i32 {
    let cb = Closure::once_into_js(f);
    web_sys::window()
        .unwrap()
        .set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), ms)
        .unwrap_or(0)
}

pub fn clear_timeout(handle: i32) {
    web_sys::window().unwrap().clear_timeout_with_handle(handle);
}

pub fn queue_microtask(f: impl FnOnce() + 'static) {
    // wasm-bindgen-futures drives local futures from the microtask queue.
    wasm_bindgen_futures::spawn_local(async move { f() });
}

/// `requestAnimationFrame(f)`.
pub fn request_animation_frame(f: impl FnOnce() + 'static) -> i32 {
    let cb = Closure::once_into_js(f);
    web_sys::window()
        .unwrap()
        .request_animation_frame(cb.unchecked_ref())
        .unwrap_or(0)
}

pub fn cancel_animation_frame(handle: i32) {
    let _ = web_sys::window().unwrap().cancel_animation_frame(handle);
}

/// Resolves after `ms` milliseconds.
pub async fn sleep(ms: i32) {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        let _ = web_sys::window()
            .unwrap()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}
