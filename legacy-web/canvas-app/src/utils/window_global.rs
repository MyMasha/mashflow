//! Reads the `window.__AGENT_CANVAS_*__` globals the server injects.

use wasm_bindgen::JsValue;

fn get(key: &str) -> Option<JsValue> {
    let window = web_sys::window()?;
    js_sys::Reflect::get(&window, &JsValue::from_str(key)).ok()
}

pub fn string(key: &str) -> Option<String> {
    get(key)?.as_string()
}

pub fn is_true(key: &str) -> bool {
    get(key).and_then(|v| v.as_bool()) == Some(true)
}
