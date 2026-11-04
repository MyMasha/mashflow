use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackendKind {
    Local,
    Cloud,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BackendAuthMode {
    #[serde(rename = "api-key")]
    ApiKey,
    #[serde(rename = "cookie")]
    Cookie,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Backend {
    pub id: String,
    pub name: String,
    pub host: String,
    pub api_key: String,
    pub kind: BackendKind,
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub auth_mode: Option<BackendAuthMode>,
    /// Changes whenever connection credentials change.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub connection_revision: Option<u64>,
}

impl Backend {
    pub fn is_cloud(&self) -> bool {
        self.kind == BackendKind::Cloud
    }
    pub fn is_local(&self) -> bool {
        self.kind == BackendKind::Local
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackendSelection {
    pub backend_id: String,
    #[serde(default)]
    pub org_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedActiveBackend {
    pub backend: Backend,
    pub org_id: Option<String>,
}
