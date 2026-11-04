//! Port of `active-store.ts` and the mutators of `ActiveBackendProvider`
//! (`contexts/active-backend-context.tsx`). The snapshot lives in a global
//! signal; reading it inside a reactive scope subscribes to changes.

use std::sync::OnceLock;

use leptos::prelude::*;

use super::health::{drop_backend_health, get_backend_health_entry, reset_backend_health};
use super::storage::{
    read_stored_active_backend, read_stored_backends, write_stored_active_backend,
    write_stored_backends,
};
use super::types::{Backend, BackendKind, BackendSelection, ResolvedActiveBackend};
use super::url_selection::{
    current_location_search, read_backend_selection_from_url, read_locked_cloud_org_from_url,
    remove_org_from_current_url,
};

pub const NO_BACKEND_ID: &str = "no-backend";

pub fn no_backend() -> Backend {
    Backend {
        id: NO_BACKEND_ID.into(),
        name: "No Backend Available".into(),
        host: String::new(),
        api_key: String::new(),
        kind: BackendKind::Local,
        auth_mode: None,
        connection_revision: None,
    }
}

pub fn is_no_backend(backend: &Backend) -> bool {
    backend.id == NO_BACKEND_ID
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub backends: Vec<Backend>,
    pub selection: Option<BackendSelection>,
    pub active: ResolvedActiveBackend,
}

/// Prefer a healthy local backend, then any local, then `backends[0]`.
fn pick_fallback_backend(backends: &[Backend]) -> Backend {
    if let Some(b) = backends.iter().find(|b| {
        b.is_local() && get_backend_health_entry(&b.id).map(|e| e.disabled) != Some(true)
    }) {
        return b.clone();
    }
    backends
        .iter()
        .find(|b| b.is_local())
        .or_else(|| backends.first())
        .cloned()
        .unwrap_or_else(no_backend)
}

fn compute_snapshot(backends: Vec<Backend>, selection: Option<BackendSelection>) -> Snapshot {
    let mut active: Option<(Backend, Option<String>)> = None;
    if let Some(sel) = &selection {
        if let Some(found) = backends.iter().find(|b| b.id == sel.backend_id) {
            active = Some((found.clone(), sel.org_id.clone()));
        }
    }
    // @spec BM-003 — Fallback on active backend removal
    let (backend, org_id) = active.unwrap_or_else(|| (pick_fallback_backend(&backends), None));
    Snapshot {
        backends,
        selection,
        active: ResolvedActiveBackend { backend, org_id },
    }
}

fn read_initial_selection(backends: &[Backend]) -> Option<BackendSelection> {
    let search = current_location_search();
    if let Some(from_url) = read_backend_selection_from_url(backends, &search) {
        write_stored_active_backend(Some(&from_url));
        return Some(from_url);
    }
    if let Some(handed_back) = read_locked_cloud_org_from_url(backends, &search) {
        write_stored_active_backend(Some(&handed_back));
        remove_org_from_current_url();
        return Some(handed_back);
    }
    read_stored_active_backend()
}

fn snapshot_signal() -> &'static ArcRwSignal<Snapshot> {
    static SNAPSHOT: OnceLock<ArcRwSignal<Snapshot>> = OnceLock::new();
    SNAPSHOT.get_or_init(|| {
        let backends = read_stored_backends();
        let selection = read_initial_selection(&backends);
        ArcRwSignal::new(compute_snapshot(backends, selection))
    })
}

/// Reactive snapshot (`useSyncExternalStore(subscribeActiveBackend, getSnapshot)`).
pub fn snapshot() -> Snapshot {
    snapshot_signal().get()
}

pub fn get_snapshot() -> Snapshot {
    snapshot_signal().get_untracked()
}

/// Reactive active backend (`useActiveBackend()`).
pub fn use_active_backend() -> ResolvedActiveBackend {
    snapshot_signal().with(|s| s.active.clone())
}

pub fn get_active_backend() -> ResolvedActiveBackend {
    snapshot_signal().with_untracked(|s| s.active.clone())
}

/// Backend used for local agent-server protocol calls; only the active one.
pub fn get_effective_local_backend() -> Option<Backend> {
    let active = get_active_backend().backend;
    (active.is_local() && !is_no_backend(&active)).then_some(active)
}

pub fn get_registered_backends() -> Vec<Backend> {
    snapshot_signal().with_untracked(|s| s.backends.clone())
}

pub fn get_active_selection() -> Option<BackendSelection> {
    snapshot_signal().with_untracked(|s| s.selection.clone())
}

pub fn set_active_selection(selection: Option<BackendSelection>) {
    write_stored_active_backend(selection.as_ref());
    let backends = get_registered_backends();
    snapshot_signal().set(compute_snapshot(backends, selection));
}

pub fn set_registered_backends(backends: Vec<Backend>) {
    write_stored_backends(&backends);
    let mut next_selection = get_active_selection();
    if let Some(sel) = &next_selection {
        if !backends.iter().any(|b| b.id == sel.backend_id) {
            next_selection = None;
            write_stored_active_backend(None);
        }
    }
    snapshot_signal().set(compute_snapshot(backends, next_selection));
}

// ── ActiveBackendProvider mutators ──────────────────────────────────────────

pub struct BackendInput {
    pub name: String,
    pub host: String,
    pub api_key: String,
    pub kind: BackendKind,
    pub auth_mode: Option<super::types::BackendAuthMode>,
}

#[derive(Default)]
pub struct BackendPatch {
    pub name: Option<String>,
    pub host: Option<String>,
    pub api_key: Option<String>,
    pub kind: Option<BackendKind>,
    pub auth_mode: Option<Option<super::types::BackendAuthMode>>,
}

fn retry_bootstrap_probe() {
    crate::api::agent_server_compatibility::clear_cached_agent_server_info();
    crate::query::invalidate_queries(&crate::query::keys::web_client_config());
}

fn apply_telemetry_selection_boundary(previous: &ResolvedActiveBackend, next: &ResolvedActiveBackend) {
    let previous_was_cloud = previous.backend.is_cloud();
    let next_is_cloud = next.backend.is_cloud();
    if !previous_was_cloud && !next_is_cloud {
        return;
    }
    crate::services::telemetry::set_telemetry_cloud_context(None);
    if next_is_cloud && (!previous_was_cloud || previous.backend.id != next.backend.id) {
        crate::services::telemetry::set_telemetry_identity(None);
    }
}

pub fn set_active(backend_id: &str, org_id: Option<String>) {
    let current = get_snapshot();
    let prev = get_active_selection();
    let prev_backend = prev.as_ref().map(|s| s.backend_id.clone());
    let prev_org = prev.as_ref().and_then(|s| s.org_id.clone());
    if Some(backend_id.to_string()) == prev_backend && org_id == prev_org {
        return;
    }
    let registered = get_registered_backends();
    let selected = registered.iter().find(|b| b.id == backend_id).cloned();
    let next_active = ResolvedActiveBackend {
        backend: selected
            .clone()
            .or_else(|| registered.first().cloned())
            .unwrap_or_else(no_backend),
        org_id: if selected.is_some() { org_id.clone() } else { None },
    };
    apply_telemetry_selection_boundary(&current.active, &next_active);
    set_active_selection(Some(BackendSelection {
        backend_id: backend_id.to_string(),
        org_id,
    }));
    retry_bootstrap_probe();
}

fn generate_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// @spec BM-001 — Auto-switch to newly connected backend
pub fn add_backend(input: BackendInput) -> Backend {
    let previous_active = get_snapshot().active;
    let next = Backend {
        id: generate_id(),
        name: input.name,
        host: input.host,
        api_key: input.api_key,
        kind: input.kind,
        auth_mode: input.auth_mode,
        connection_revision: None,
    };
    let mut list = get_registered_backends();
    list.push(next.clone());
    apply_telemetry_selection_boundary(
        &previous_active,
        &ResolvedActiveBackend {
            backend: next.clone(),
            org_id: None,
        },
    );
    set_registered_backends(list);
    set_active_selection(Some(BackendSelection {
        backend_id: next.id.clone(),
        org_id: None,
    }));
    retry_bootstrap_probe();
    next
}

pub fn update_backend(id: &str, patch: BackendPatch) {
    let registered = get_registered_backends();
    let prev = registered.iter().find(|b| b.id == id).cloned();
    let active_before = get_snapshot().active.backend.id;
    let host_changed = matches!((&patch.host, &prev), (Some(h), Some(p)) if *h != p.host);
    let key_changed = matches!((&patch.api_key, &prev), (Some(k), Some(p)) if *k != p.api_key);
    let list: Vec<Backend> = registered
        .into_iter()
        .map(|b| {
            if b.id != id {
                return b;
            }
            let revision = if host_changed || key_changed {
                Some(b.connection_revision.unwrap_or(0) + 1)
            } else {
                b.connection_revision
            };
            Backend {
                name: patch.name.clone().unwrap_or(b.name),
                host: patch.host.clone().unwrap_or(b.host),
                api_key: patch.api_key.clone().unwrap_or(b.api_key),
                kind: patch.kind.unwrap_or(b.kind),
                auth_mode: patch.auth_mode.unwrap_or(b.auth_mode),
                connection_revision: revision,
                id: b.id,
            }
        })
        .collect();
    set_registered_backends(list);
    if host_changed || key_changed {
        reset_backend_health(id);
        if active_before == id {
            if prev.as_ref().is_some_and(|p| p.is_cloud()) {
                crate::services::telemetry::set_telemetry_cloud_context(None);
                crate::services::telemetry::set_telemetry_identity(None);
            }
            retry_bootstrap_probe();
        }
    }
}

pub fn remove_backend(id: &str) {
    let registered = get_registered_backends();
    let removed = registered.iter().find(|b| b.id == id).cloned();
    let was_active_cloud = removed
        .as_ref()
        .is_some_and(|r| r.is_cloud() && get_snapshot().active.backend.id == r.id);
    set_registered_backends(registered.into_iter().filter(|b| b.id != id).collect());
    if was_active_cloud {
        crate::services::telemetry::set_telemetry_cloud_context(None);
        crate::services::telemetry::set_telemetry_identity(None);
    }
    drop_backend_health(id);
    retry_bootstrap_probe();
}
