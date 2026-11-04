//! Port of `src/api/client-source.ts`.

pub const AGENT_CANVAS_CLIENT_SOURCE: &str = "agent_canvas";
pub const AGENT_CANVAS_CLIENT_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const OPENHANDS_CLIENT_HEADER: &str = "X-OpenHands-Client";
pub const OPENHANDS_CLIENT_VERSION_HEADER: &str = "X-OpenHands-Client-Version";
pub const OPENHANDS_TELEMETRY_DISTINCT_ID_HEADER: &str = "X-OpenHands-Telemetry-Distinct-Id";

pub fn agent_canvas_client_headers() -> Vec<(String, String)> {
    vec![
        (OPENHANDS_CLIENT_HEADER.into(), AGENT_CANVAS_CLIENT_SOURCE.into()),
        (OPENHANDS_CLIENT_VERSION_HEADER.into(), AGENT_CANVAS_CLIENT_VERSION.into()),
    ]
}
