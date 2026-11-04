//! Port of `src/stores/sidebar-store.ts`.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use super::persist::Persisted;
use crate::utils::storage;

const STORAGE_KEY: &str = "openhands-sidebar";
const LEGACY_STORAGE_KEY: &str = "openhands-sidebar-collapsed";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SidebarState {
    pub collapsed: bool,
}

pub fn sidebar() -> &'static Persisted<SidebarState> {
    static S: OnceLock<Persisted<SidebarState>> = OnceLock::new();
    S.get_or_init(|| {
        let store: Persisted<SidebarState> = Persisted::load(STORAGE_KEY, 0);
        // One-shot migration from the previous raw-string format.
        let legacy = storage::local_get(LEGACY_STORAGE_KEY);
        let upgraded = storage::local_get(STORAGE_KEY).is_some();
        if !upgraded {
            if let Some(v) = legacy.as_deref().filter(|v| *v == "true" || *v == "false") {
                store.update(|s| s.collapsed = v == "true");
            }
        }
        if legacy.is_some() {
            storage::local_remove(LEGACY_STORAGE_KEY);
        }
        store
    })
}

/// Reactive `collapsed`.
pub fn collapsed() -> bool {
    sidebar().with(|s| s.collapsed)
}

pub fn set_collapsed(value: bool) {
    sidebar().update(|s| s.collapsed = value);
}
