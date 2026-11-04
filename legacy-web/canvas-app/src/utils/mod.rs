pub mod base_path;
pub mod cn;
pub mod storage;
pub mod tw_merge;
pub mod window_global;
pub mod api_error_message;
pub mod timers;
pub mod mobile_section_nav;
pub mod user_facing_error;
pub mod websocket_url;

/// `a.localeCompare(b)` (via `Intl.Collator` semantics of the browser).
pub fn locale_compare(a: &str, b: &str) -> std::cmp::Ordering {
    let r = js_sys::JsString::from(a).locale_compare(b, &js_sys::Array::new(), &js_sys::Object::new());
    r.cmp(&0)
}
pub mod classes;
pub mod format;
pub mod path_utils;

/// `downloadBlob(blob, filename)`.
pub fn download_blob(blob: &web_sys::Blob, filename: &str) {
    use wasm_bindgen::JsCast;
    let Ok(url) = web_sys::Url::create_object_url_with_blob(blob) else { return };
    let document = web_sys::window().unwrap().document().unwrap();
    let link: web_sys::HtmlAnchorElement = document.create_element("a").unwrap().unchecked_into();
    link.set_href(&url);
    link.set_download(filename);
    if let Some(body) = document.body() {
        let _ = body.append_child(&link);
        link.click();
        let _ = body.remove_child(&link);
    }
    let _ = web_sys::Url::revoke_object_url(&url);
}

/// `transformVSCodeUrl`.
pub fn transform_vscode_url(url: Option<&str>) -> Option<String> {
    let url = url?;
    let Ok(parsed) = web_sys::Url::new(url) else {
        return Some(url.to_string());
    };
    let host = web_sys::window().and_then(|w| w.location().hostname().ok()).unwrap_or_default();
    if parsed.hostname() == "localhost" && host != "localhost" {
        parsed.set_hostname(&host);
        return Some(parsed.href());
    }
    Some(url.to_string())
}
