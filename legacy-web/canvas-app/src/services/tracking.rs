//! `useTracking()` event helpers; forwarded to the telemetry service.

pub fn track(event: &str) {
    crate::services::telemetry::capture(event, serde_json::Value::Null);
}
