//! The remaining `@openhands/typescript-client` wrappers (File, VSCode, LLM,
//! Skills, MCP, Git, Workspaces, AgentProfiles, Profiles, MetaProfiles,
//! Plugins, Hooks, Tool, Shared, SubAgents, CanvasExtensions, Bash, Server,
//! Settings) plus the runtime transport and feature-version gates.

use std::cell::RefCell;
use std::collections::HashMap;

use serde_json::{json, Value};

use crate::api::agent_server_compatibility::compare_agent_server_versions;
use crate::api::client_options::ClientOptions;
use crate::api::error::{ApiError, ApiResult};
use crate::api::http::{Body, HttpClient, HttpResponse, Method, RequestOptions};

fn enc(s: &str) -> String {
    String::from(js_sys::encode_uri_component(s))
}

thread_local! {
    /// `getCachedAgentServerInfo(client)` cache keyed by host + key.
    static SERVER_INFO: RefCell<HashMap<String, Value>> = RefCell::new(HashMap::new());
}

pub fn clear_agent_server_info_cache() {
    SERVER_INFO.with(|c| c.borrow_mut().clear());
}

async fn cached_server_info(client: &HttpClient) -> ApiResult<Value> {
    let key = format!("{}|{}", client.base_url, client.api_key.clone().unwrap_or_default());
    if let Some(v) = SERVER_INFO.with(|c| c.borrow().get(&key).cloned()) {
        return Ok(v);
    }
    let info = client.get("/server_info", RequestOptions::default()).await?.data;
    SERVER_INFO.with(|c| c.borrow_mut().insert(key, info.clone()));
    Ok(info)
}

pub struct FeatureRequirement {
    pub feature: &'static str,
    pub display_name: &'static str,
    pub min_version: &'static str,
}

pub const REQ_WORKSPACES: FeatureRequirement = FeatureRequirement { feature: "workspaces", display_name: "Workspaces", min_version: "1.23.0" };
pub const REQ_HOOKS: FeatureRequirement = FeatureRequirement { feature: "hooks", display_name: "Hooks API", min_version: "1.23.0" };
pub const REQ_MCP_TEST: FeatureRequirement = FeatureRequirement { feature: "mcp-test", display_name: "MCP test API", min_version: "1.23.0" };
pub const REQ_MCP_OAUTH: FeatureRequirement = FeatureRequirement { feature: "mcp-oauth", display_name: "MCP OAuth API", min_version: "1.31.0" };

pub const AGENT_SERVER_VERSION_ERROR: &str = "AgentServerVersionError";

pub fn is_agent_server_version_error(e: &ApiError) -> bool {
    e.name() == AGENT_SERVER_VERSION_ERROR
}

async fn assert_supports(client: &HttpClient, req: &FeatureRequirement) -> ApiResult<Value> {
    let info = cached_server_info(client).await?;
    let actual = info["version"]
        .as_str()
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or("unknown")
        .to_string();
    match compare_agent_server_versions(&actual, req.min_version) {
        Some(c) if c >= 0 => Ok(info),
        _ => Err(ApiError::named(
            AGENT_SERVER_VERSION_ERROR,
            format!(
                "{} requires agent-server {} or newer; this backend is running {actual}. Please upgrade your agent-server backend.",
                req.display_name, req.min_version
            ),
        )),
    }
}

/// Client for one Agent Server host (optionally conversation-scoped).
pub struct AgentServer {
    pub http: HttpClient,
    pub conversation_id: Option<String>,
}

impl AgentServer {
    pub fn new(options: &ClientOptions) -> Self {
        Self {
            http: options.http(),
            conversation_id: options.conversation_id.clone(),
        }
    }

    // ── runtime transport (ConversationScopedHttpClient) ────────────────────
    async fn runtime(&self, method: Method, path: &str, body: Body, mut opts: RequestOptions) -> ApiResult<HttpResponse> {
        let Some(cid) = &self.conversation_id else {
            return self.http.request(method, path, body, opts).await;
        };
        if cid.trim().is_empty() {
            return Err(ApiError::plain("A runtime requires a conversation ID"));
        }
        if !path.starts_with("/api/") || path.contains('?') || path.contains('#') || path.contains('\\') {
            return Err(ApiError::plain("Runtime requests require an API path and separate query parameters"));
        }
        let info = match cached_server_info(&self.http).await {
            Ok(i) => Some(i),
            Err(e) if e.status() == Some(404) => None,
            Err(e) => {
                clear_agent_server_info_cache();
                return Err(e);
            }
        };
        let scoped = info
            .as_ref()
            .and_then(|i| i["capabilities"].as_array())
            .is_some_and(|c| c.iter().any(|v| v == "conversation_runtime_routes_v1"));
        if scoped {
            let p = format!("/api/conversations/{}{}", enc(cid), &path[4..]);
            self.http.request(method, &p, body, opts).await
        } else {
            opts.params.push(("cid".into(), cid.clone()));
            self.http.request(method, path, body, opts).await
        }
    }

    // ── Server ──────────────────────────────────────────────────────────────
    pub async fn get_server_info(&self) -> ApiResult<Value> {
        Ok(self.http.get("/server_info", RequestOptions::default()).await?.data)
    }
    pub async fn get_alive(&self) -> ApiResult<Value> {
        Ok(self.http.get("/alive", RequestOptions::default()).await?.data)
    }
    pub async fn get_health(&self) -> ApiResult<Value> {
        Ok(self.http.get("/health", RequestOptions::default()).await?.data)
    }
    pub async fn get_ready(&self) -> ApiResult<Value> {
        let mut o = RequestOptions::default();
        o.acceptable_status_codes = Some(vec![200, 503]);
        Ok(self.http.get("/ready", o).await?.data)
    }

    // ── Settings ────────────────────────────────────────────────────────────
    pub async fn get_agent_schema(&self) -> ApiResult<Value> {
        Ok(self.http.get("/api/settings/agent-schema", RequestOptions::default()).await?.data)
    }
    pub async fn get_conversation_schema(&self) -> ApiResult<Value> {
        Ok(self.http.get("/api/settings/conversation-schema", RequestOptions::default()).await?.data)
    }
    pub async fn get_settings(&self, expose_secrets: Option<&str>) -> ApiResult<Value> {
        let mut o = RequestOptions::default();
        if let Some(e) = expose_secrets {
            o = o.header("X-Expose-Secrets", e);
        }
        Ok(self.http.get("/api/settings", o).await?.data)
    }
    pub async fn update_settings(&self, request: Value) -> ApiResult<Value> {
        Ok(self.http.patch("/api/settings", Some(request), RequestOptions::default()).await?.data)
    }
    pub async fn create_mcp_server(&self, key: &str, server: Value) -> ApiResult<Value> {
        Ok(self.http.post(&format!("/api/settings/mcp/{}", enc(key)), Some(server), RequestOptions::default()).await?.data)
    }
    pub async fn patch_mcp_server(&self, key: &str, patch: Value) -> ApiResult<Value> {
        Ok(self.http.patch(&format!("/api/settings/mcp/{}", enc(key)), Some(patch), RequestOptions::default()).await?.data)
    }
    pub async fn delete_mcp_server(&self, key: &str) -> ApiResult<Value> {
        Ok(self.http.delete(&format!("/api/settings/mcp/{}", enc(key)), RequestOptions::default()).await?.data)
    }
    pub async fn list_secrets(&self, agent_profile_id: Option<&str>) -> ApiResult<Value> {
        let mut o = RequestOptions::default();
        if let Some(id) = agent_profile_id {
            o = o.param("agent_profile_id", id);
        }
        Ok(self.http.get("/api/settings/secrets", o).await?.data)
    }
    pub async fn upsert_secret(&self, request: Value) -> ApiResult<Value> {
        Ok(self.http.put("/api/settings/secrets", Some(request), RequestOptions::default()).await?.data)
    }
    pub async fn get_secret(&self, name: &str) -> ApiResult<String> {
        Ok(self
            .http
            .get(&format!("/api/settings/secrets/{}", enc(name)), RequestOptions::default().text())
            .await?
            .text())
    }
    pub async fn delete_secret(&self, name: &str) -> ApiResult<Value> {
        Ok(self.http.delete(&format!("/api/settings/secrets/{}", enc(name)), RequestOptions::default()).await?.data)
    }

    // ── LLM profiles (ProfilesClient) ───────────────────────────────────────
    pub async fn list_profiles(&self) -> ApiResult<Value> {
        Ok(self.http.get("/api/profiles", RequestOptions::default()).await?.data)
    }
    pub async fn get_profile(&self, name: &str, expose_secrets: Option<&str>) -> ApiResult<Value> {
        let mut o = RequestOptions::default();
        if let Some(e) = expose_secrets {
            o = o.header("X-Expose-Secrets", e);
        }
        Ok(self.http.get(&format!("/api/profiles/{}", enc(name)), o).await?.data)
    }
    pub async fn save_profile(&self, name: &str, request: Value) -> ApiResult<Value> {
        Ok(self.http.post(&format!("/api/profiles/{}", enc(name)), Some(request), RequestOptions::default()).await?.data)
    }
    pub async fn delete_profile(&self, name: &str) -> ApiResult<Value> {
        Ok(self.http.delete(&format!("/api/profiles/{}", enc(name)), RequestOptions::default()).await?.data)
    }
    pub async fn rename_profile(&self, name: &str, new_name: &str) -> ApiResult<Value> {
        Ok(self
            .http
            .post(&format!("/api/profiles/{}/rename", enc(name)), Some(json!({ "new_name": new_name })), RequestOptions::default())
            .await?
            .data)
    }
    pub async fn activate_profile(&self, name: &str) -> ApiResult<Value> {
        Ok(self.http.post(&format!("/api/profiles/{}/activate", enc(name)), Some(json!({})), RequestOptions::default()).await?.data)
    }
    pub async fn validate_profile(&self, name: &str, request: Value) -> ApiResult<Value> {
        Ok(self.http.post(&format!("/api/profiles/{}/validate", enc(name)), Some(request), RequestOptions::default()).await?.data)
    }

    // ── Agent profiles ──────────────────────────────────────────────────────
    pub async fn list_agent_profiles(&self) -> ApiResult<Value> {
        Ok(self.http.get("/api/agent-profiles", RequestOptions::default()).await?.data)
    }
    pub async fn get_agent_profile(&self, name: &str, expose_secrets: Option<&str>) -> ApiResult<Value> {
        let mut o = RequestOptions::default();
        if let Some(e) = expose_secrets {
            o = o.header("X-Expose-Secrets", e);
        }
        Ok(self.http.get(&format!("/api/agent-profiles/{}", enc(name)), o).await?.data)
    }
    pub async fn save_agent_profile(&self, name: &str, profile: Value) -> ApiResult<Value> {
        Ok(self.http.post(&format!("/api/agent-profiles/{}", enc(name)), Some(profile), RequestOptions::default()).await?.data)
    }
    pub async fn delete_agent_profile(&self, name: &str) -> ApiResult<Value> {
        Ok(self.http.delete(&format!("/api/agent-profiles/{}", enc(name)), RequestOptions::default()).await?.data)
    }
    pub async fn rename_agent_profile(&self, name: &str, new_name: &str) -> ApiResult<Value> {
        Ok(self
            .http
            .post(&format!("/api/agent-profiles/{}/rename", enc(name)), Some(json!({ "new_name": new_name })), RequestOptions::default())
            .await?
            .data)
    }
    pub async fn activate_agent_profile(&self, profile_id: &str) -> ApiResult<Value> {
        Ok(self
            .http
            .post(&format!("/api/agent-profiles/{}/activate", enc(profile_id)), Some(json!({})), RequestOptions::default())
            .await?
            .data)
    }
    pub async fn materialize_agent_profile(&self, name: &str, draft: Option<Value>) -> ApiResult<Value> {
        let body = match draft {
            Some(d) => json!({ "profile": d }),
            None => json!({}),
        };
        Ok(self.http.post(&format!("/api/agent-profiles/{}/materialize", enc(name)), Some(body), RequestOptions::default()).await?.data)
    }

    // ── Meta profiles ───────────────────────────────────────────────────────
    pub async fn list_meta_profiles(&self) -> ApiResult<Value> {
        Ok(self.http.get("/api/meta-profiles", RequestOptions::default()).await?.data)
    }
    pub async fn get_meta_profile(&self, name: &str) -> ApiResult<Value> {
        Ok(self.http.get(&format!("/api/meta-profiles/{}", enc(name)), RequestOptions::default()).await?.data)
    }
    pub async fn save_meta_profile(&self, name: &str, config: Value) -> ApiResult<Value> {
        Ok(self.http.post(&format!("/api/meta-profiles/{}", enc(name)), Some(config), RequestOptions::default()).await?.data)
    }
    pub async fn delete_meta_profile(&self, name: &str) -> ApiResult<Value> {
        Ok(self.http.delete(&format!("/api/meta-profiles/{}", enc(name)), RequestOptions::default()).await?.data)
    }
    pub async fn activate_meta_profile(&self, name: &str) -> ApiResult<Value> {
        Ok(self.http.post(&format!("/api/meta-profiles/{}/activate", enc(name)), Some(json!({})), RequestOptions::default()).await?.data)
    }

    // ── LLM metadata ────────────────────────────────────────────────────────
    pub async fn get_providers(&self) -> ApiResult<Value> {
        Ok(self.http.get("/api/llm/providers", RequestOptions::default()).await?.data["providers"].clone())
    }
    pub async fn get_models(&self, provider: Option<&str>) -> ApiResult<Value> {
        let mut o = RequestOptions::default();
        if let Some(p) = provider {
            o = o.param("provider", p);
        }
        Ok(self.http.get("/api/llm/models", o).await?.data["models"].clone())
    }
    pub async fn get_verified_models(&self) -> ApiResult<Value> {
        Ok(self.http.get("/api/llm/models/verified", RequestOptions::default()).await?.data["models"].clone())
    }
    pub async fn get_openai_subscription_models(&self) -> ApiResult<Value> {
        Ok(self.http.get("/api/llm/subscription/openai/models", RequestOptions::default()).await?.data["models"].clone())
    }
    pub async fn get_openai_subscription_status(&self) -> ApiResult<Value> {
        Ok(self.http.get("/api/llm/subscription/openai/status", RequestOptions::default()).await?.data)
    }
    pub async fn start_openai_subscription_device_login(&self) -> ApiResult<Value> {
        Ok(self.http.post("/api/llm/subscription/openai/device/start", None, RequestOptions::default()).await?.data)
    }
    pub async fn poll_openai_subscription_device_login(&self, device_code: &str) -> ApiResult<Value> {
        Ok(self
            .http
            .post("/api/llm/subscription/openai/device/poll", Some(json!({ "device_code": device_code })), RequestOptions::default())
            .await?
            .data)
    }
    pub async fn logout_openai_subscription(&self) -> ApiResult<Value> {
        Ok(self.http.post("/api/llm/subscription/openai/logout", None, RequestOptions::default()).await?.data)
    }

    // ── Skills ──────────────────────────────────────────────────────────────
    pub async fn get_skills(&self, request: Value) -> ApiResult<Value> {
        Ok(self.http.post("/api/skills", Some(request), RequestOptions::default()).await?.data)
    }
    pub async fn sync_skills(&self) -> ApiResult<Value> {
        Ok(self.http.post("/api/skills/sync", Some(json!({})), RequestOptions::default()).await?.data)
    }
    pub async fn install_skill(&self, request: Value) -> ApiResult<Value> {
        Ok(self.http.post("/api/skills/install", Some(request), RequestOptions::default()).await?.data)
    }
    pub async fn list_installed_skills(&self) -> ApiResult<Value> {
        Ok(self.http.get("/api/skills/installed", RequestOptions::default()).await?.data)
    }
    pub async fn get_installed_skill(&self, name: &str) -> ApiResult<Value> {
        Ok(self.http.get(&format!("/api/skills/installed/{}", enc(name)), RequestOptions::default()).await?.data)
    }
    pub async fn toggle_skill(&self, name: &str, enabled: bool) -> ApiResult<Value> {
        Ok(self
            .http
            .patch(&format!("/api/skills/installed/{}", enc(name)), Some(json!({ "enabled": enabled })), RequestOptions::default())
            .await?
            .data)
    }
    pub async fn uninstall_skill(&self, name: &str) -> ApiResult<Value> {
        Ok(self.http.delete(&format!("/api/skills/installed/{}", enc(name)), RequestOptions::default()).await?.data)
    }
    pub async fn refresh_skill(&self, name: &str) -> ApiResult<Value> {
        Ok(self.http.post(&format!("/api/skills/installed/{}/refresh", enc(name)), None, RequestOptions::default()).await?.data)
    }
    pub async fn get_skills_marketplace(&self) -> ApiResult<Value> {
        Ok(self.http.get("/api/skills/marketplace", RequestOptions::default()).await?.data)
    }

    // ── MCP ─────────────────────────────────────────────────────────────────
    pub async fn test_mcp_server(&self, request: Value) -> ApiResult<Value> {
        assert_supports(&self.http, &REQ_MCP_TEST).await?;
        let timeout = request["timeout"].as_f64().unwrap_or(15.0);
        Ok(self
            .http
            .post("/api/mcp/test", Some(request), RequestOptions::default().timeout((timeout * 1000.0 + 5000.0) as u32))
            .await?
            .data)
    }
    pub async fn start_mcp_oauth(&self, request: Value) -> ApiResult<Value> {
        assert_supports(&self.http, &REQ_MCP_OAUTH).await?;
        let timeout = request["timeout"].as_f64().unwrap_or(15.0);
        Ok(self
            .http
            .post("/api/mcp/oauth/start", Some(request), RequestOptions::default().timeout((timeout * 1000.0 + 5000.0) as u32))
            .await?
            .data)
    }
    pub async fn get_mcp_oauth_status(&self, job_id: &str) -> ApiResult<Value> {
        assert_supports(&self.http, &REQ_MCP_OAUTH).await?;
        Ok(self.http.get(&format!("/api/mcp/oauth/status/{}", enc(job_id)), RequestOptions::default()).await?.data)
    }
    pub async fn submit_mcp_oauth_callback(&self, job_id: &str, request: Value) -> ApiResult<Value> {
        assert_supports(&self.http, &REQ_MCP_OAUTH).await?;
        Ok(self.http.post(&format!("/api/mcp/oauth/callback/{}", enc(job_id)), Some(request), RequestOptions::default()).await?.data)
    }

    // ── Git ─────────────────────────────────────────────────────────────────
    pub async fn search_repositories(&self, provider: &str, query: Option<&str>, limit: Option<u32>, page_id: Option<&str>) -> ApiResult<Value> {
        let mut o = RequestOptions::default().param("provider", provider);
        if let Some(q) = query {
            o = o.param("query", q);
        }
        if let Some(l) = limit {
            o = o.param("limit", l);
        }
        if let Some(p) = page_id {
            o = o.param("page_id", p);
        }
        Ok(self.http.get("/api/git/repositories/search", o).await?.data)
    }

    // ── Workspaces ──────────────────────────────────────────────────────────
    pub async fn list_workspaces(&self) -> ApiResult<Value> {
        assert_supports(&self.http, &REQ_WORKSPACES).await?;
        Ok(self.http.get("/api/workspaces", RequestOptions::default()).await?.data)
    }
    pub async fn add_workspaces(&self, workspaces: Value) -> ApiResult<Value> {
        assert_supports(&self.http, &REQ_WORKSPACES).await?;
        Ok(self.http.post("/api/workspaces", Some(json!({ "workspaces": workspaces })), RequestOptions::default()).await?.data)
    }
    pub async fn delete_workspace(&self, path: &str) -> ApiResult<Value> {
        assert_supports(&self.http, &REQ_WORKSPACES).await?;
        Ok(self.http.delete("/api/workspaces", RequestOptions::default().param("path", path)).await?.data)
    }
    pub async fn add_workspace_parents(&self, parents: Value) -> ApiResult<Value> {
        assert_supports(&self.http, &REQ_WORKSPACES).await?;
        Ok(self.http.post("/api/workspaces/parents", Some(json!({ "parents": parents })), RequestOptions::default()).await?.data)
    }
    pub async fn delete_workspace_parent(&self, path: &str) -> ApiResult<Value> {
        assert_supports(&self.http, &REQ_WORKSPACES).await?;
        Ok(self.http.delete("/api/workspaces/parents", RequestOptions::default().param("path", path)).await?.data)
    }

    // ── Plugins ─────────────────────────────────────────────────────────────
    pub async fn get_plugins(&self, request: Value) -> ApiResult<Value> {
        Ok(self.http.post("/api/plugins", Some(request), RequestOptions::default()).await?.data)
    }
    pub async fn get_plugins_marketplace(&self) -> ApiResult<Value> {
        Ok(self.http.get("/api/plugins/marketplace", RequestOptions::default()).await?.data)
    }
    pub async fn install_plugin(&self, request: Value) -> ApiResult<Value> {
        Ok(self.http.post("/api/plugins/install", Some(request), RequestOptions::default()).await?.data)
    }
    pub async fn list_installed_plugins(&self) -> ApiResult<Value> {
        Ok(self.http.get("/api/plugins/installed", RequestOptions::default()).await?.data)
    }
    pub async fn set_plugin_enabled(&self, name: &str, enabled: bool) -> ApiResult<Value> {
        Ok(self
            .http
            .patch(&format!("/api/plugins/installed/{}", enc(name)), Some(json!({ "enabled": enabled })), RequestOptions::default())
            .await?
            .data)
    }
    pub async fn uninstall_plugin(&self, name: &str) -> ApiResult<Value> {
        Ok(self.http.delete(&format!("/api/plugins/installed/{}", enc(name)), RequestOptions::default()).await?.data)
    }
    pub async fn refresh_plugin(&self, name: &str) -> ApiResult<Value> {
        Ok(self.http.post(&format!("/api/plugins/installed/{}/refresh", enc(name)), None, RequestOptions::default()).await?.data)
    }

    // ── Hooks / tools / shared / sub-agents ─────────────────────────────────
    pub async fn load_hooks(&self, request: Value) -> ApiResult<Value> {
        assert_supports(&self.http, &REQ_HOOKS).await?;
        Ok(self.http.post("/api/hooks", Some(request), RequestOptions::default()).await?.data)
    }
    pub async fn list_tools(&self) -> ApiResult<Value> {
        Ok(self.http.get("/api/tools/", RequestOptions::default()).await?.data)
    }
    pub async fn get_tool_catalog(&self) -> ApiResult<Value> {
        Ok(self.http.get("/api/tools/catalog", RequestOptions::default()).await?.data)
    }
    pub async fn get_shared_conversations(&self, ids: &[String]) -> ApiResult<Value> {
        let mut o = RequestOptions::default();
        for id in ids {
            o.params.push(("ids".into(), id.clone()));
        }
        Ok(self.http.get("/api/shared-conversations", o).await?.data)
    }
    pub async fn search_shared_events(&self, conversation_id: &str, limit: Option<u32>, page_id: Option<&str>) -> ApiResult<Value> {
        let mut o = RequestOptions::default().param("conversation_id", conversation_id);
        if let Some(l) = limit {
            o = o.param("limit", l);
        }
        if let Some(p) = page_id {
            o = o.param("page_id", p);
        }
        Ok(self.http.get("/api/shared-events/search", o).await?.data)
    }
    pub async fn get_sub_agents(&self, request: Value) -> ApiResult<Value> {
        Ok(self.http.post("/api/sub-agents", Some(request), RequestOptions::default()).await?.data)
    }

    // ── File (runtime-scoped) ───────────────────────────────────────────────
    pub async fn search_subdirectories(&self, path: &str, page_id: Option<&str>, limit: Option<u32>, include_hidden: bool) -> ApiResult<Value> {
        let mut o = RequestOptions::default().param("path", path);
        if let Some(p) = page_id {
            o = o.param("page_id", p);
        }
        if let Some(l) = limit {
            o = o.param("limit", l);
        }
        if include_hidden {
            o = o.param("include_hidden", true);
        }
        Ok(self.http.get("/api/file/search_subdirs", o).await?.data)
    }
    pub async fn get_home(&self, include_hidden: bool) -> ApiResult<Value> {
        let mut o = RequestOptions::default();
        if include_hidden {
            o = o.param("include_hidden", true);
        }
        Ok(self.http.get("/api/file/home", o).await?.data)
    }
    pub async fn download_file(&self, path: &str) -> ApiResult<send_wrapper::SendWrapper<web_sys::Blob>> {
        let r = self.runtime(Method::Get, "/api/file/download", Body::None, RequestOptions::default().param("path", path).blob()).await?;
        r.blob.ok_or_else(|| ApiError::plain("Empty download"))
    }
    pub async fn download_text_file(&self, path: &str) -> ApiResult<String> {
        let blob = self.download_file(path).await?;
        let text = wasm_bindgen_futures::JsFuture::from(blob.text()).await.map_err(|_| ApiError::plain("Failed to decode file"))?;
        Ok(text.as_string().unwrap_or_default())
    }
    pub async fn upload_file(&self, file: &web_sys::Blob, destination: &str, file_name: &str) -> ApiResult<Value> {
        let fd = web_sys::FormData::new().unwrap();
        let _ = fd.append_with_blob_and_filename("file", file, file_name);
        let r = self
            .runtime(
                Method::Post,
                "/api/file/upload",
                Body::FormData(send_wrapper::SendWrapper::new(fd)),
                RequestOptions::default().param("path", destination),
            )
            .await?;
        Ok(r.data)
    }
    pub async fn download_trajectory(&self, conversation_id: &str) -> ApiResult<send_wrapper::SendWrapper<web_sys::Blob>> {
        let r = self
            .runtime(
                Method::Get,
                &format!("/api/file/download-trajectory/{}", enc(conversation_id)),
                Body::None,
                RequestOptions::default().blob(),
            )
            .await?;
        r.blob.ok_or_else(|| ApiError::plain("Empty download"))
    }

    // ── VSCode (runtime-scoped) ─────────────────────────────────────────────
    pub async fn get_vscode_url(&self, base_url: Option<&str>, workspace_dir: Option<&str>) -> ApiResult<Option<String>> {
        let mut o = RequestOptions::default();
        if let Some(b) = base_url {
            o = o.param("base_url", b);
        }
        if let Some(w) = workspace_dir {
            o = o.param("workspace_dir", w);
        }
        let r = self.runtime(Method::Get, "/api/vscode/url", Body::None, o).await?;
        Ok(r.data["url"].as_str().map(str::to_string))
    }
    pub async fn get_vscode_status(&self) -> ApiResult<Value> {
        Ok(self.runtime(Method::Get, "/api/vscode/status", Body::None, RequestOptions::default()).await?.data)
    }

    // ── Bash (runtime-scoped) ───────────────────────────────────────────────
    pub async fn search_bash_events(&self, params: &[(&str, String)]) -> ApiResult<Value> {
        let mut o = RequestOptions::default();
        for (k, v) in params {
            o.params.push((k.to_string(), v.clone()));
        }
        Ok(self.runtime(Method::Get, "/api/bash/bash_events/search", Body::None, o).await?.data)
    }
    pub async fn start_bash_command(&self, command: &str, cwd: Option<&str>, timeout: Option<f64>) -> ApiResult<Value> {
        let mut payload = json!({ "command": command });
        if let Some(c) = cwd {
            payload["cwd"] = json!(c);
        }
        if let Some(t) = timeout {
            payload["timeout"] = json!(t.floor());
        }
        Ok(self.runtime(Method::Post, "/api/bash/start_bash_command", Body::Json(payload), RequestOptions::default()).await?.data)
    }
    pub async fn execute_bash_command(&self, command: &str, cwd: Option<&str>, timeout: Option<f64>) -> ApiResult<Value> {
        let mut payload = json!({ "command": command });
        if let Some(c) = cwd {
            payload["cwd"] = json!(c);
        }
        if let Some(t) = timeout {
            payload["timeout"] = json!(t.floor());
        }
        let secs = payload["timeout"].as_f64().filter(|t| *t != 0.0).unwrap_or(30.0);
        Ok(self
            .runtime(
                Method::Post,
                "/api/bash/execute_bash_command",
                Body::Json(payload),
                RequestOptions::default().timeout(((secs + 10.0) * 1000.0) as u32),
            )
            .await?
            .data)
    }
    pub async fn clear_bash_events(&self) -> ApiResult<Value> {
        Ok(self.runtime(Method::Delete, "/api/bash/bash_events", Body::None, RequestOptions::default()).await?.data)
    }
    pub async fn stop_bash_command(&self, command_id: &str) -> ApiResult<()> {
        match self
            .runtime(Method::Post, &format!("/api/bash/bash_commands/{command_id}/stop"), Body::Json(json!({})), RequestOptions::default())
            .await
        {
            Ok(_) => Ok(()),
            Err(e) if e.is_http_error() && e.status() == Some(404) => Ok(()),
            Err(e) => Err(e),
        }
    }

    // ── Canvas extensions backends ──────────────────────────────────────────
    fn backend_path(name: &str, suffix: &str) -> String {
        format!("/api/canvas-extensions/installed/{}/backend{suffix}", enc(name))
    }
    pub async fn get_extension_backend_status(&self, name: &str) -> ApiResult<Value> {
        Ok(self.http.get(&Self::backend_path(name, ""), RequestOptions::default()).await?.data)
    }
    pub async fn prepare_extension_backend(&self, name: &str, revision: Value) -> ApiResult<Value> {
        Ok(self.http.post(&Self::backend_path(name, "/prepare"), Some(json!({ "revision": revision })), RequestOptions::default()).await?.data)
    }
    pub async fn start_extension_backend(&self, name: &str, revision: Value) -> ApiResult<Value> {
        Ok(self.http.post(&Self::backend_path(name, "/start"), Some(json!({ "revision": revision })), RequestOptions::default()).await?.data)
    }
    pub async fn stop_extension_backend(&self, name: &str) -> ApiResult<Value> {
        Ok(self.http.post(&Self::backend_path(name, "/stop"), None, RequestOptions::default()).await?.data)
    }
    pub async fn get_extension_backend_logs(&self, name: &str, limit_bytes: u32) -> ApiResult<Value> {
        Ok(self.http.get(&Self::backend_path(name, "/logs"), RequestOptions::default().param("limit_bytes", limit_bytes)).await?.data)
    }
    pub async fn delete_extension_backend_data(&self, name: &str) -> ApiResult<Value> {
        Ok(self.http.delete(&Self::backend_path(name, "/data"), RequestOptions::default()).await?.data)
    }
}
