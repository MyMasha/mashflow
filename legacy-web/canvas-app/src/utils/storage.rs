//! Web Storage helpers. Every access is wrapped like the original `try {…}`
//! blocks: inaccessible storage (private mode, sandboxed frames) never throws.

fn local() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok().flatten()
}

fn session() -> Option<web_sys::Storage> {
    web_sys::window()?.session_storage().ok().flatten()
}

pub fn local_get(key: &str) -> Option<String> {
    local()?.get_item(key).ok().flatten()
}

pub fn local_set(key: &str, value: &str) -> bool {
    local().is_some_and(|s| s.set_item(key, value).is_ok())
}

pub fn local_remove(key: &str) {
    if let Some(s) = local() {
        let _ = s.remove_item(key);
    }
}

pub fn local_available() -> bool {
    local().is_some()
}

pub fn session_get(key: &str) -> Option<String> {
    session()?.get_item(key).ok().flatten()
}

pub fn session_set(key: &str, value: &str) -> bool {
    session().is_some_and(|s| s.set_item(key, value).is_ok())
}

pub fn session_remove(key: &str) {
    if let Some(s) = session() {
        let _ = s.remove_item(key);
    }
}

/// `JSON.parse(localStorage.getItem(key))`, `None` on any failure.
pub fn local_get_json(key: &str) -> Option<serde_json::Value> {
    serde_json::from_str(&local_get(key)?).ok()
}

pub fn local_set_json(key: &str, value: &serde_json::Value) -> bool {
    local_set(key, &value.to_string())
}
