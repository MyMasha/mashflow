//! Port of `src/api/cloud/organization-suspension-store.ts`.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use leptos::prelude::*;

use crate::api::error::ApiError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrganizationSuspension {
    Organization,
    Membership,
}

fn store() -> &'static ArcRwSignal<BTreeMap<String, OrganizationSuspension>> {
    static S: OnceLock<ArcRwSignal<BTreeMap<String, OrganizationSuspension>>> = OnceLock::new();
    S.get_or_init(|| ArcRwSignal::new(BTreeMap::new()))
}

fn key(backend_id: &str, org_id: &str) -> String {
    format!("{backend_id}:{org_id}")
}

pub fn record_organization_suspension(backend_id: &str, org_id: Option<&str>, error: &ApiError) {
    let Some(org_id) = org_id.filter(|o| !o.is_empty()) else { return };
    if !error.is_http_error() || error.status() != Some(403) {
        return;
    }
    let suspension = match error.response_data().and_then(|r| r.get("detail")).and_then(|d| d.as_str()) {
        Some("Organization is suspended") => OrganizationSuspension::Organization,
        Some("User membership is suspended") => OrganizationSuspension::Membership,
        _ => return,
    };
    let k = key(backend_id, org_id);
    if store().with_untracked(|s| s.get(&k) == Some(&suspension)) {
        return;
    }
    store().update(|s| {
        s.insert(k, suspension);
    });
}

/// Reactive lookup.
pub fn get_organization_suspension(backend_id: &str, org_id: Option<&str>) -> Option<OrganizationSuspension> {
    let org_id = org_id?;
    store().with(|s| s.get(&key(backend_id, org_id)).copied())
}
