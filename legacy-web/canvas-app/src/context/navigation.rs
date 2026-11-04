//! Port of `context/navigation-context.tsx` + the react-router provider.

use leptos::prelude::*;
use leptos_router::hooks::{use_location, use_navigate};
use leptos_router::NavigateOptions;

#[derive(Clone, Copy)]
pub struct Navigation {
    pub current_path: Memo<String>,
    pub conversation_id: Memo<Option<String>>,
    pub search: Memo<String>,
}

fn conversation_id_from_path(path: &str) -> Option<String> {
    let rest = path.strip_prefix("/conversations/")?;
    let id = rest.split('/').next().unwrap_or("");
    (!id.is_empty()).then(|| id.to_string())
}

/// `useNavigation()`.
pub fn use_navigation() -> Navigation {
    if let Some(nav) = use_context::<Navigation>() {
        return nav;
    }
    let location = use_location();
    let pathname = location.pathname;
    let search = location.search;
    let current_path = Memo::new(move |_| pathname.get());
    let conversation_id = Memo::new(move |_| conversation_id_from_path(&current_path.get()));
    let search = Memo::new(move |_| search.get());
    let nav = Navigation {
        current_path,
        conversation_id,
        search,
    };
    provide_context(nav);
    nav
}

/// `navigate(to, { replace })`.
pub fn navigate(to: &str, replace: bool) {
    let navigate = use_navigate();
    navigate(
        to,
        NavigateOptions {
            replace,
            ..Default::default()
        },
    );
}

/// A navigate function usable from event handlers (captures the router).
pub fn use_navigate_fn() -> impl Fn(&str, bool) + Clone + Send + Sync + 'static {
    let navigate = send_wrapper::SendWrapper::new(use_navigate());
    move |to: &str, replace: bool| {
        (navigate)(
            to,
            NavigateOptions {
                replace,
                ..Default::default()
            },
        )
    }
}

/// `currentPath` matches `to` (pathname only), honoring `end`.
pub fn is_path_active(current_path: &str, to: &str, end: bool) -> bool {
    let path = to.split(['?', '#']).next().unwrap_or("");
    if path == "/" || end {
        return current_path == path;
    }
    current_path == path || current_path.starts_with(&format!("{path}/"))
}
