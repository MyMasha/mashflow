//! Backend-scoped helpers (`use-backend-scoped-path.ts`).

use crate::api::backend_registry::active_store::{is_no_backend, use_active_backend};
use crate::api::backend_registry::url_selection::with_backend_selection_params;

/// `useBackendScopedPath()(path)` — reactive on the active backend.
pub fn backend_scoped_path(path: &str) -> String {
    let active = use_active_backend();
    if is_no_backend(&active.backend) {
        return path.to_string();
    }
    with_backend_selection_params(path, &active)
}
