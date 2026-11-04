//! Port of `url-selection.ts` — `?backend=`/`?org=` pinning for links.

use super::default_backend::LOCKED_CLOUD_BACKEND_ID;
use super::types::{Backend, BackendSelection, ResolvedActiveBackend};

pub const BACKEND_QUERY_PARAM: &str = "backend";
pub const ORG_QUERY_PARAM: &str = "org";

fn params(search: &str) -> Option<web_sys::UrlSearchParams> {
    web_sys::UrlSearchParams::new_with_str(search).ok()
}

pub fn with_backend_selection_params(path: &str, active: &ResolvedActiveBackend) -> String {
    if active.backend.id.is_empty() {
        return path.to_string();
    }
    let (without_fragment, fragment) = match path.find('#') {
        Some(i) => (&path[..i], &path[i..]),
        None => (path, ""),
    };
    let (pathname, existing) = match without_fragment.find('?') {
        Some(i) => (&without_fragment[..i], &without_fragment[i + 1..]),
        None => (without_fragment, ""),
    };
    let Some(p) = params(existing) else {
        return path.to_string();
    };
    p.set(BACKEND_QUERY_PARAM, &active.backend.id);
    if let Some(org) = active.org_id.as_deref().filter(|o| !o.is_empty()) {
        p.set(ORG_QUERY_PARAM, org);
    }
    format!("{pathname}?{}{fragment}", String::from(p.to_string()))
}

pub fn read_backend_selection_from_url(backends: &[Backend], search: &str) -> Option<BackendSelection> {
    if search.is_empty() {
        return None;
    }
    let p = params(search)?;
    let backend_id = p.get(BACKEND_QUERY_PARAM).filter(|s| !s.is_empty())?;
    if !backends.iter().any(|b| b.id == backend_id) {
        return None;
    }
    let org_id = p.get(ORG_QUERY_PARAM).filter(|s| !s.is_empty());
    Some(BackendSelection { backend_id, org_id })
}

pub fn read_locked_cloud_org_from_url(backends: &[Backend], search: &str) -> Option<BackendSelection> {
    if search.is_empty() {
        return None;
    }
    let p = params(search)?;
    if p.has(BACKEND_QUERY_PARAM) {
        return None;
    }
    let org_id = p.get(ORG_QUERY_PARAM).filter(|s| !s.is_empty())?;
    if !backends.iter().any(|b| b.id == LOCKED_CLOUD_BACKEND_ID) {
        return None;
    }
    Some(BackendSelection {
        backend_id: LOCKED_CLOUD_BACKEND_ID.into(),
        org_id: Some(org_id),
    })
}

pub fn remove_org_from_current_url() {
    let Some(window) = web_sys::window() else { return };
    let Ok(href) = window.location().href() else { return };
    let Ok(url) = web_sys::Url::new(&href) else { return };
    let sp = url.search_params();
    if !sp.has(ORG_QUERY_PARAM) {
        return;
    }
    sp.delete(ORG_QUERY_PARAM);
    if let Ok(history) = window.history() {
        let state = history.state().unwrap_or(wasm_bindgen::JsValue::NULL);
        let _ = history.replace_state_with_url(
            &state,
            "",
            Some(&format!("{}{}{}", url.pathname(), url.search(), url.hash())),
        );
    }
}

pub fn current_location_search() -> String {
    web_sys::window()
        .and_then(|w| w.location().search().ok())
        .unwrap_or_default()
}
