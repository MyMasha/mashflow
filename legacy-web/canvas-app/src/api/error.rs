//! Errors raised by the API layer. They model the three error shapes the
//! original app distinguishes: the typed client's `HttpError`, an
//! `AxiosError`, and a plain `Error` (with its `cause` chain).

use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub enum ApiError {
    /// `@openhands/typescript-client` `HttpError` — the server answered.
    Http {
        status: u16,
        status_text: String,
        /// Parsed JSON body, raw text body, or `null`.
        response: Value,
        message: String,
    },
    /// `AxiosError` (services still built on axios).
    Axios {
        status: Option<u16>,
        message: String,
        code: Option<String>,
        data: Option<Value>,
        url: Option<String>,
    },
    /// Plain `Error` with name and `cause` message chain.
    Error {
        name: String,
        message: String,
        causes: Vec<String>,
    },
}

impl ApiError {
    pub fn plain(message: impl Into<String>) -> Self {
        ApiError::Error {
            name: "Error".into(),
            message: message.into(),
            causes: vec![],
        }
    }

    pub fn named(name: impl Into<String>, message: impl Into<String>) -> Self {
        ApiError::Error {
            name: name.into(),
            message: message.into(),
            causes: vec![],
        }
    }

    pub fn with_cause(message: impl Into<String>, cause: impl Into<String>) -> Self {
        ApiError::Error {
            name: "Error".into(),
            message: message.into(),
            causes: vec![cause.into()],
        }
    }

    /// HTTP status for `HttpError`/`AxiosError` responses.
    pub fn status(&self) -> Option<u16> {
        match self {
            ApiError::Http { status, .. } => Some(*status),
            ApiError::Axios { status, .. } => *status,
            ApiError::Error { .. } => None,
        }
    }

    pub fn message(&self) -> &str {
        match self {
            ApiError::Http { message, .. } | ApiError::Axios { message, .. } | ApiError::Error { message, .. } => {
                message
            }
        }
    }

    pub fn name(&self) -> &str {
        match self {
            ApiError::Http { .. } => "HttpError",
            ApiError::Axios { .. } => "AxiosError",
            ApiError::Error { name, .. } => name,
        }
    }

    /// The error's message followed by its causes' messages.
    pub fn message_chain(&self) -> Vec<String> {
        let mut out = vec![self.message().to_string()];
        if let ApiError::Error { causes, .. } = self {
            out.extend(causes.iter().cloned());
        }
        out.retain(|m| !m.is_empty());
        out.truncate(4);
        out
    }

    /// The response body (`HttpError.response` / `AxiosError.response.data`).
    pub fn response_data(&self) -> Option<&Value> {
        match self {
            ApiError::Http { response, .. } => Some(response),
            ApiError::Axios { data, .. } => data.as_ref(),
            ApiError::Error { .. } => None,
        }
    }

    pub fn is_http_error(&self) -> bool {
        matches!(self, ApiError::Http { .. })
    }

    pub fn is_axios_error(&self) -> bool {
        matches!(self, ApiError::Axios { .. })
    }

    /// Whether the server answered (as opposed to network/CORS/timeouts).
    pub fn has_response(&self) -> bool {
        self.status().is_some()
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for ApiError {}

pub type ApiResult<T> = Result<T, ApiError>;
