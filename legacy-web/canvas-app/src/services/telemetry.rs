//! Telemetry service (port of `src/services/telemetry.ts`) — filled in with
//! the analytics port; these entry points are what the backend store calls.

pub fn set_telemetry_cloud_context(_context: Option<String>) {}

pub fn set_telemetry_identity(_identity: Option<String>) {}

/// Capture a product analytics event (no-op until consent is granted).
pub fn capture(_event: &str, _properties: serde_json::Value) {}
