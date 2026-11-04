//! Ports of `api-error-message.ts` and `retrieve-axios-error-message.ts`.

use serde_json::Value;

use crate::api::error::ApiError;
use crate::utils::user_facing_error::get_user_facing_connection_error_message_chain;

const AGENT_SERVER_GENERIC_DETAIL: &str = "Internal Server Error";

/// `getApiErrorBody`.
pub fn get_api_error_body(error: &ApiError) -> Option<&Value> {
    error.response_data()
}

fn validation_field(loc: &Value) -> Option<String> {
    loc.as_array()?
        .iter()
        .rev()
        .find_map(|p| p.as_str().filter(|s| !s.is_empty()).map(str::to_string))
}

fn validation_detail_message(detail: &Value) -> Option<String> {
    let arr = detail.as_array()?;
    let entries: Vec<(Option<String>, String)> = arr
        .iter()
        .filter_map(|item| {
            let msg = item.get("msg")?.as_str().filter(|m| !m.is_empty())?;
            Some((item.get("loc").and_then(validation_field), msg.to_string()))
        })
        .collect();
    match entries.len() {
        0 => None,
        1 => Some(entries[0].1.clone()),
        _ => Some(
            entries
                .iter()
                .map(|(f, m)| match f {
                    Some(f) => format!("{f}: {m}"),
                    None => m.clone(),
                })
                .collect::<Vec<_>>()
                .join("; "),
        ),
    }
}

fn is_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// `getApiErrorMessage(error, fallback)`.
pub fn get_api_error_message(error: &ApiError, fallback: &str) -> String {
    if let Some(body) = get_api_error_body(error).filter(|b| b.is_object() || b.is_array()) {
        if body.is_object() {
            let str_of = |k: &str| body.get(k).and_then(Value::as_str).filter(|s| !s.is_empty());
            if let Some(m) = str_of("message") {
                return m.to_string();
            }
            let detail = body.get("detail").cloned().unwrap_or(Value::Null);
            let validation = validation_detail_message(&detail);
            let structured = detail
                .as_object()
                .and_then(|o| o.get("message"))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let detail_message = detail
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .or(validation)
                .or(structured);
            if let Some(exc) = str_of("exception") {
                if detail_message.is_none() || detail_message.as_deref() == Some(AGENT_SERVER_GENERIC_DETAIL) {
                    return exc.to_string();
                }
            }
            if let Some(d) = detail_message {
                return d;
            }
            if let Some(e) = str_of("error") {
                return e.to_string();
            }
        }
    }
    if error.is_http_error() {
        return fallback.to_string();
    }
    if !error.message().is_empty() {
        return error.message().to_string();
    }
    fallback.to_string()
}

/// `hasApiErrorResponse`.
pub fn has_api_error_response(error: &ApiError) -> bool {
    get_api_error_body(error).is_some_and(is_truthy) || error.is_http_error()
}

/// `getApiOrConnectionErrorMessage`.
pub fn get_api_or_connection_error_message(error: &ApiError, fallback: &str) -> String {
    if has_api_error_response(error) {
        return get_api_error_message(error, fallback);
    }
    get_user_facing_connection_error_message_chain(&error.message_chain())
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

/// `retrieveAxiosErrorMessage`.
pub fn retrieve_axios_error_message(error: &ApiError) -> String {
    if error.is_http_error() {
        return get_api_error_message(error, "");
    }
    if let ApiError::Axios { data, message, .. } = error {
        let data = data.clone().unwrap_or(Value::Null);
        let extracted = data
            .get("error")
            .filter(|v| is_truthy(v))
            .or_else(|| data.get("message").filter(|v| is_truthy(v)))
            .map(|v| v.as_str().map(str::to_string).unwrap_or_else(|| v.to_string()))
            .unwrap_or_else(|| message.clone());
        let chain = vec![extracted.clone()];
        return get_user_facing_connection_error_message_chain(&chain).unwrap_or(extracted);
    }
    let chain = error.message_chain();
    get_user_facing_connection_error_message_chain(&chain)
        .unwrap_or_else(|| error.message().to_string())
}
