//! Port of `default-backend.ts`.

use super::types::{Backend, BackendAuthMode, BackendKind};
use crate::api::agent_server_config::{
    get_agent_server_base_url, get_agent_server_session_api_key, get_cookie_auth_cloud_host,
    get_locked_cloud_host,
};

pub const SEEDED_DEFAULT_BACKEND_ID: &str = "default-local";
pub const DEFAULT_LOCAL_BACKEND_NAME: &str = "Local";
pub const LOCKED_CLOUD_BACKEND_ID: &str = "locked-cloud";
pub const LOCKED_CLOUD_BACKEND_NAME: &str = "OpenHands Cloud";

pub fn make_locked_cloud_backend() -> Option<Backend> {
    get_locked_cloud_host()?;
    let host = get_cookie_auth_cloud_host()?;
    Some(Backend {
        id: LOCKED_CLOUD_BACKEND_ID.into(),
        name: LOCKED_CLOUD_BACKEND_NAME.into(),
        host,
        api_key: String::new(),
        kind: BackendKind::Cloud,
        auth_mode: Some(BackendAuthMode::Cookie),
        connection_revision: None,
    })
}

/// The seeded local backend; `None` unless both a host and API key exist
/// (and never in locked-to-Cloud deployments).
pub fn make_default_local_backend() -> Option<Backend> {
    if get_locked_cloud_host().is_some() {
        return None;
    }
    let host = get_agent_server_base_url()?;
    let api_key = get_agent_server_session_api_key()?;
    Some(Backend {
        id: SEEDED_DEFAULT_BACKEND_ID.into(),
        name: DEFAULT_LOCAL_BACKEND_NAME.into(),
        host,
        api_key,
        kind: BackendKind::Local,
        auth_mode: None,
        connection_revision: None,
    })
}
