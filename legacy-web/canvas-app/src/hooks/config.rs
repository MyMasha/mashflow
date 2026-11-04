//! Port of `src/hooks/query/use-config.ts` + `OptionService.getConfig`.

use serde::{Deserialize, Serialize};

use crate::api::agent_server_compatibility::{
    is_agent_server_auth_error, is_agent_server_unavailable_error, load_agent_server_info,
};
use crate::api::error::ApiResult;
use crate::query::{use_query, Query, QueryOptions, Retry};
use crate::query::keys;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WebClientFeatureFlags {
    pub hide_llm_settings: bool,
    pub hide_users_page: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WebClientConfig {
    pub feature_flags: WebClientFeatureFlags,
    pub providers_configured: Vec<String>,
    #[serde(default)]
    pub maintenance_start_time: Option<String>,
    #[serde(default)]
    pub recaptcha_site_key: Option<String>,
    #[serde(default)]
    pub faulty_models: Vec<String>,
    #[serde(default)]
    pub error_message: Option<String>,
    pub updated_at: String,
}

fn now_iso() -> String {
    js_sys::Date::new_0().to_iso_string().into()
}

/// `OptionService.getConfig()`.
pub async fn get_config() -> ApiResult<WebClientConfig> {
    load_agent_server_info().await?;
    Ok(WebClientConfig {
        feature_flags: WebClientFeatureFlags {
            hide_llm_settings: false,
            hide_users_page: true,
        },
        providers_configured: Vec::new(),
        maintenance_start_time: None,
        recaptcha_site_key: None,
        faulty_models: Vec::new(),
        error_message: None,
        updated_at: now_iso(),
    })
}

/// `useConfig({ enabled })`.
pub fn use_config(enabled: impl Into<leptos::prelude::Signal<bool>>) -> Query<WebClientConfig> {
    use_query(
        QueryOptions::new(keys::web_client_config(), |_| get_config())
            .enabled(enabled)
            .retry(Retry::Custom(std::rc::Rc::new(|failure_count, error| {
                !is_agent_server_unavailable_error(error)
                    && !is_agent_server_auth_error(error)
                    && failure_count < 3
            })))
            .disable_toast()
            .stale_time(5.0 * 60.0 * 1000.0)
            .gc_time(15.0 * 60.0 * 1000.0),
    )
}
