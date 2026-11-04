//! Port of `src/hooks/use-pinned-home-route.ts`.

use std::sync::OnceLock;

use leptos::prelude::*;

use crate::api::backend_registry::active_store::{is_no_backend, use_active_backend};
use crate::manifests::automation_interface::{automation_list_path, has_automation_interface};
use crate::utils::storage;

pub const PINNED_HOME_ROUTE_KEY: &str = "oh:pinned-home-route";
pub const CUSTOMIZE_PATH: &str = "/customize";

pub fn get_pinned_home_route_key(backend_id: &str, org_id: Option<&str>) -> String {
    format!(
        "{PINNED_HOME_ROUTE_KEY}:{backend_id}:{}",
        org_id.unwrap_or("-")
    )
}

pub fn is_pinnable_route(path: &str) -> bool {
    if path == CUSTOMIZE_PATH {
        return true;
    }
    if path == automation_list_path() {
        return has_automation_interface();
    }
    false
}

fn sanitize_pinned_route(value: Option<String>) -> Option<String> {
    value.filter(|v| !v.is_empty()).filter(|v| is_pinnable_route(v))
}

/// Synchronous read used by route loaders.
pub fn read_pinned_home_route() -> Option<String> {
    let active = crate::api::backend_registry::active_store::get_active_backend();
    if is_no_backend(&active.backend) {
        return None;
    }
    let key = get_pinned_home_route_key(&active.backend.id, active.org_id.as_deref());
    let raw = storage::local_get(&key)?;
    let parsed: Option<String> = serde_json::from_str(&raw).ok();
    sanitize_pinned_route(parsed)
}

fn version_signal() -> &'static ArcRwSignal<u64> {
    static VERSION: OnceLock<ArcRwSignal<u64>> = OnceLock::new();
    VERSION.get_or_init(|| ArcRwSignal::new(0))
}

fn read_for_active() -> Option<String> {
    let active = use_active_backend();
    if is_no_backend(&active.backend) {
        return None;
    }
    let key = get_pinned_home_route_key(&active.backend.id, active.org_id.as_deref());
    let raw = storage::local_get(&key)?;
    let parsed: Option<String> = serde_json::from_str(&raw).ok();
    sanitize_pinned_route(parsed)
}

fn write_for_active(value: Option<&str>) {
    let active = use_active_backend();
    if is_no_backend(&active.backend) {
        return;
    }
    let key = get_pinned_home_route_key(&active.backend.id, active.org_id.as_deref());
    match value {
        Some(path) => {
            if let Ok(json) = serde_json::to_string(path) {
                storage::local_set(&key, &json);
            }
        }
        None => storage::local_remove(&key),
    }
    version_signal().update(|v| *v += 1);
}

#[derive(Clone, Copy)]
pub struct PinnedHomeRoute {
    /// Reactive pin for the active backend + org.
    pub pinned_route: Memo<Option<String>>,
}

impl PinnedHomeRoute {
    pub fn is_pinned_route(&self, path: &str) -> bool {
        self.pinned_route.get().as_deref() == Some(path)
    }

    pub fn toggle_pinned_route(&self, path: &str) {
        if self.pinned_route.get_untracked().as_deref() == Some(path) {
            write_for_active(None);
            return;
        }
        if !is_pinnable_route(path) {
            return;
        }
        write_for_active(Some(path));
    }
}

/// `usePinnedHomeRoute()`.
pub fn use_pinned_home_route() -> PinnedHomeRoute {
    let version = version_signal();
    let pinned_route = Memo::new(move |_| {
        version.track();
        read_for_active()
    });
    PinnedHomeRoute { pinned_route }
}
