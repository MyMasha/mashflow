//! Port of `src/utils/websocket-url.ts`.

fn window_location() -> web_sys::Location {
    web_sys::window().unwrap().location()
}

fn extract_base_host(conversation_url: Option<&str>) -> String {
    let loc = window_location();
    let fallback = loc.host().unwrap_or_default();
    let Some(cu) = conversation_url.filter(|u| !u.starts_with('/')) else {
        return fallback;
    };
    let Ok(url) = web_sys::Url::new(cu) else {
        return fallback;
    };
    let url_hostname = url.hostname();
    let browser_hostname = loc.hostname().ok().filter(|h| !h.is_empty()).or_else(|| {
        loc.host().ok().map(|h| h.split(':').next().unwrap_or("").to_string())
    });
    if let Some(bh) = browser_hostname {
        if (url_hostname == "localhost" || url_hostname == "127.0.0.1")
            && bh != "localhost"
            && bh != "127.0.0.1"
            && !bh.is_empty()
        {
            return format!("{bh}:{}", url.port());
        }
    }
    url.host()
}

fn extract_path_prefix(conversation_url: Option<&str>) -> String {
    let Some(cu) = conversation_url.filter(|u| !u.starts_with('/')) else {
        return String::new();
    };
    let Ok(url) = web_sys::Url::new(cu) else {
        return String::new();
    };
    let pathname = url.pathname();
    let before = pathname.split("/api/conversations").next().unwrap_or("");
    before.strip_suffix('/').unwrap_or(before).to_string()
}

fn conversation_url_protocol(conversation_url: Option<&str>) -> Option<String> {
    let cu = conversation_url.filter(|u| !u.starts_with('/'))?;
    web_sys::Url::new(cu).ok().map(|u| u.protocol())
}

fn page_is_secure() -> bool {
    window_location().protocol().ok().as_deref() == Some("https:")
}

pub fn build_http_base_url(conversation_url: Option<&str>) -> String {
    let base_host = extract_base_host(conversation_url);
    let prefix = extract_path_prefix(conversation_url);
    let target_secure = conversation_url_protocol(conversation_url).as_deref() == Some("https:");
    let protocol = if page_is_secure() || target_secure { "https:" } else { "http:" };
    format!("{protocol}//{base_host}{prefix}")
}

/// `ws(s)://host[/prefix]/sockets/session/{conversationId}`.
pub fn build_web_socket_url(conversation_id: Option<&str>, conversation_url: Option<&str>) -> Option<String> {
    let id = conversation_id.filter(|i| !i.is_empty())?;
    let base_host = extract_base_host(conversation_url);
    let prefix = extract_path_prefix(conversation_url);
    let target_secure = conversation_url_protocol(conversation_url).as_deref() == Some("https:");
    let protocol = if page_is_secure() || target_secure { "wss:" } else { "ws:" };
    Some(format!("{protocol}//{base_host}{prefix}/sockets/session/{id}"))
}
