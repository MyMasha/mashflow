//! Port of `@openhands/typescript-client` `ConversationClient`.

use serde_json::{json, Value};

use crate::api::client_options::ClientOptions;
use crate::api::error::ApiResult;
use crate::api::http::{HttpClient, RequestOptions};

pub struct ConversationClient {
    client: HttpClient,
}

fn params(pairs: &[(&str, Option<String>)]) -> RequestOptions {
    let mut o = RequestOptions::default();
    for (k, v) in pairs {
        if let Some(v) = v {
            o.params.push((k.to_string(), v.clone()));
        }
    }
    o
}

impl ConversationClient {
    pub fn new(options: &ClientOptions) -> Self {
        Self { client: options.http() }
    }

    pub fn http(&self) -> &HttpClient {
        &self.client
    }

    pub async fn create_conversation(&self, payload: Value) -> ApiResult<Value> {
        let first = self.client.post("/api/conversations", Some(payload.clone()), RequestOptions::default()).await;
        match first {
            Ok(r) => Ok(r.data),
            Err(e) => {
                if e.is_http_error() || !payload["conversation_id"].is_string() || !self.supports_create_retry().await {
                    return Err(e);
                }
                Ok(self.client.post("/api/conversations", Some(payload), RequestOptions::default()).await?.data)
            }
        }
    }

    async fn supports_create_retry(&self) -> bool {
        match self.client.get("/server_info", RequestOptions::default()).await {
            Ok(r) => r.data["capabilities"]
                .as_array()
                .is_some_and(|c| c.iter().any(|v| v == "idempotent_conversation_create_v1")),
            Err(_) => false,
        }
    }

    /// `searchConversations({ limit, page_id, sort_order, ... })`.
    pub async fn search_conversations(&self, opts: &[(&str, Option<String>)]) -> ApiResult<Value> {
        Ok(self.client.get("/api/conversations/search", params(opts)).await?.data)
    }

    pub async fn count_conversations(&self, opts: &[(&str, Option<String>)]) -> ApiResult<Value> {
        Ok(self.client.get("/api/conversations/count", params(opts)).await?.data)
    }

    pub async fn get_conversations(&self, ids: &[String]) -> ApiResult<Value> {
        let mut o = RequestOptions::default();
        for id in ids {
            o.params.push(("ids".into(), id.clone()));
        }
        Ok(self.client.get("/api/conversations", o).await?.data)
    }

    pub async fn get_conversation(&self, id: &str) -> ApiResult<Value> {
        Ok(self.client.get(&format!("/api/conversations/{id}"), RequestOptions::default()).await?.data)
    }

    pub async fn get_runtime(&self, id: &str) -> ApiResult<Value> {
        Ok(self.client.get(&format!("/api/conversations/{id}/runtime"), RequestOptions::default()).await?.data)
    }

    pub async fn reprovision_runtime(&self, id: &str) -> ApiResult<Value> {
        Ok(self
            .client
            .post(&format!("/api/conversations/{id}/runtime/reprovision"), Some(json!({})), RequestOptions::default())
            .await?
            .data)
    }

    pub async fn search_events(&self, id: &str, opts: &[(&str, Option<String>)]) -> ApiResult<Value> {
        Ok(self.client.get(&format!("/api/conversations/{id}/events/search"), params(opts)).await?.data)
    }

    pub async fn get_event(&self, id: &str, event_id: &str) -> ApiResult<Value> {
        Ok(self
            .client
            .get(&format!("/api/conversations/{id}/events/{event_id}"), RequestOptions::default())
            .await?
            .data)
    }

    pub async fn send_event(&self, id: &str, mut event: Value, run: Option<bool>) -> ApiResult<()> {
        if let (Some(run), Some(obj)) = (run, event.as_object_mut()) {
            obj.insert("run".into(), json!(run));
        }
        self.client
            .post(&format!("/api/conversations/{id}/events"), Some(event), RequestOptions::default())
            .await?;
        Ok(())
    }

    async fn post_empty(&self, path: String) -> ApiResult<Value> {
        Ok(self.client.post(&path, Some(json!({})), RequestOptions::default()).await?.data)
    }

    pub async fn pause_conversation(&self, id: &str) -> ApiResult<Value> {
        self.post_empty(format!("/api/conversations/{id}/pause")).await
    }
    pub async fn interrupt_conversation(&self, id: &str) -> ApiResult<Value> {
        self.post_empty(format!("/api/conversations/{id}/interrupt")).await
    }
    pub async fn run_conversation(&self, id: &str) -> ApiResult<Value> {
        self.post_empty(format!("/api/conversations/{id}/run")).await
    }
    pub async fn stop_goal(&self, id: &str) -> ApiResult<Value> {
        self.post_empty(format!("/api/conversations/{id}/goal/stop")).await
    }
    pub async fn resume_goal(&self, id: &str) -> ApiResult<Value> {
        self.post_empty(format!("/api/conversations/{id}/goal/resume")).await
    }
    pub async fn condense_conversation(&self, id: &str) -> ApiResult<Value> {
        self.post_empty(format!("/api/conversations/{id}/condense")).await
    }

    pub async fn start_goal(&self, id: &str, request: Value) -> ApiResult<Value> {
        Ok(self
            .client
            .post(&format!("/api/conversations/{id}/goal"), Some(request), RequestOptions::default())
            .await?
            .data)
    }

    pub async fn ask_agent(&self, id: &str, question: &str) -> ApiResult<Value> {
        Ok(self
            .client
            .post(&format!("/api/conversations/{id}/ask_agent"), Some(json!({ "question": question })), RequestOptions::default())
            .await?
            .data)
    }

    pub async fn get_event_count(&self, id: &str, opts: &[(&str, Option<String>)]) -> ApiResult<Value> {
        Ok(self.client.get(&format!("/api/conversations/{id}/events/count"), params(opts)).await?.data)
    }

    pub async fn respond_to_confirmation(&self, id: &str, request: Value) -> ApiResult<Value> {
        Ok(self
            .client
            .post(&format!("/api/conversations/{id}/events/respond_to_confirmation"), Some(request), RequestOptions::default())
            .await?
            .data)
    }

    pub async fn set_confirmation_policy(&self, id: &str, policy: Value) -> ApiResult<Value> {
        let request = if policy.get("policy").is_some() { policy } else { json!({ "policy": policy }) };
        Ok(self
            .client
            .post(&format!("/api/conversations/{id}/confirmation_policy"), Some(request), RequestOptions::default())
            .await?
            .data)
    }

    pub async fn set_security_analyzer(&self, id: &str, analyzer: Value) -> ApiResult<Value> {
        let request = if analyzer.get("security_analyzer").is_some() {
            analyzer
        } else {
            json!({ "security_analyzer": analyzer })
        };
        Ok(self
            .client
            .post(&format!("/api/conversations/{id}/security_analyzer"), Some(request), RequestOptions::default())
            .await?
            .data)
    }

    pub async fn update_secrets(&self, id: &str, request: Value) -> ApiResult<Value> {
        Ok(self
            .client
            .post(&format!("/api/conversations/{id}/secrets"), Some(request), RequestOptions::default())
            .await?
            .data)
    }

    pub async fn fork_conversation(&self, id: &str, request: Value, include_skills: Option<bool>) -> ApiResult<Value> {
        let o = params(&[("include_skills", include_skills.map(|b| b.to_string()))]);
        Ok(self.client.post(&format!("/api/conversations/{id}/fork"), Some(request), o).await?.data)
    }

    pub async fn navigate_conversation(&self, id: &str, request: Value, include_skills: Option<bool>) -> ApiResult<Value> {
        let o = params(&[("include_skills", include_skills.map(|b| b.to_string()))]);
        Ok(self.client.post(&format!("/api/conversations/{id}/navigate"), Some(request), o).await?.data)
    }

    pub async fn switch_profile(&self, id: &str, profile_name: &str) -> ApiResult<()> {
        self.client
            .post(&format!("/api/conversations/{id}/switch_profile"), Some(json!({ "profile_name": profile_name })), RequestOptions::default())
            .await?;
        Ok(())
    }

    pub async fn switch_llm(&self, id: &str, llm: Value) -> ApiResult<()> {
        self.client
            .post(&format!("/api/conversations/{id}/switch_llm"), Some(json!({ "llm": llm })), RequestOptions::default())
            .await?;
        Ok(())
    }

    pub async fn switch_acp_model(&self, id: &str, model: &str) -> ApiResult<()> {
        self.client
            .post(&format!("/api/conversations/{id}/switch_acp_model"), Some(json!({ "model": model })), RequestOptions::default())
            .await?;
        Ok(())
    }

    pub async fn delete_conversation(&self, id: &str) -> ApiResult<()> {
        self.client.delete(&format!("/api/conversations/{id}"), RequestOptions::default()).await?;
        Ok(())
    }

    pub async fn update_conversation(&self, id: &str, update: Value) -> ApiResult<Value> {
        Ok(self
            .client
            .patch(&format!("/api/conversations/{id}"), Some(update), RequestOptions::default())
            .await?
            .data)
    }
}
