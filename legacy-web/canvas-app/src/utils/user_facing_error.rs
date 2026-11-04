//! Port of `src/utils/user-facing-error.ts`. Error chains are represented as
//! the list of messages collected from an error and its causes.

pub const CORS_OR_NETWORK_ERROR_MESSAGE: &str = "Disconnected (check URL or network). Check that the backend URL is correct and the backend server is reachable. If the backend is on another origin, check that it allows this frontend origin.";

pub const BACKEND_REQUEST_TIMEOUT_MESSAGE: &str =
    "Disconnected (request timed out). Check that the backend URL is correct and reachable.";

pub fn is_cors_or_network_error_message(message: Option<&str>) -> bool {
    let Some(message) = message.filter(|m| !m.is_empty()) else {
        return false;
    };
    let n = message.to_lowercase();
    n.contains("disconnected (check cors or network)")
        || n.contains("disconnected (check url or network)")
        || n.contains("blocked by cors")
        || n.contains("failed to fetch")
        || n.contains("network error")
        || n.contains("load failed")
        || n.contains("networkerror when attempting to fetch resource")
        || (n.contains("cors") && n.contains("blocked"))
}

pub fn is_backend_request_timeout_message(message: Option<&str>) -> bool {
    let Some(message) = message.filter(|m| !m.is_empty()) else {
        return false;
    };
    let n = message.to_lowercase();
    n.contains("request timeout") || n.contains("timeout after") || n.contains("backend request timed out")
}

/// `getUserFacingConnectionErrorMessage` over a single message.
pub fn get_user_facing_connection_error_message(message: Option<&str>) -> Option<String> {
    get_user_facing_connection_error_message_chain(&message.into_iter().map(str::to_string).collect::<Vec<_>>())
}

/// Same, over an error's message chain (error, cause, cause's cause, …).
pub fn get_user_facing_connection_error_message_chain(messages: &[String]) -> Option<String> {
    let messages: Vec<&str> = messages.iter().map(String::as_str).filter(|m| !m.is_empty()).collect();
    if messages.iter().any(|m| is_cors_or_network_error_message(Some(m))) {
        return Some(CORS_OR_NETWORK_ERROR_MESSAGE.to_string());
    }
    if messages.iter().any(|m| is_backend_request_timeout_message(Some(m))) {
        return Some(BACKEND_REQUEST_TIMEOUT_MESSAGE.to_string());
    }
    messages.first().map(|m| m.to_string())
}
