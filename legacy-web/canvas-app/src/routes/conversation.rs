//! Provisional conversation route: resolves the conversation title and renders
//! its chrome. The chat surface (events, websocket, terminal, files, browser)
//! is the next milestone.

use leptos::prelude::*;

use crate::api::conversation::service;
use crate::api::conversation::types::AppConversation;
use crate::components::shared::navigation_link::NavigationLink;
use crate::context::navigation::use_navigation;
use crate::i18n::t;
use crate::icons::{SvgProps, LUCIDE_ARROW_LEFT};
use crate::query::{use_query, QueryOptions, Retry};
use crate::components::features::sidebar::sidebar_layout::SIDEBAR_ICON_BUTTON_CLASS;
use serde_json::json;

#[component]
pub fn ConversationScreen() -> impl IntoView {
    let nav = use_navigation();
    let conversation_id = move || nav.conversation_id.get().unwrap_or_default();
    let query = use_query(
        QueryOptions::new(
            Signal::derive(move || json!(["user", "conversation", conversation_id()])),
            |key: serde_json::Value| async move {
                let id = key[2].as_str().unwrap_or_default().to_string();
                let found = service::batch_get_app_conversations(&[id]).await?;
                Ok::<Option<AppConversation>, _>(found.into_iter().next().flatten())
            },
        )
        .retry(Retry::Never)
        .disable_toast(),
    );
    let title = move || {
        query
            .data()
            .and_then(|conversation| conversation).and_then(|conversation| conversation.title)
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| conversation_id())
    };
    let back_label = t("SIDEBAR$NEW_CHAT");
    view! {
        <div data-testid="conversation-screen" class="flex h-full min-h-0 flex-col">
            <header class="flex h-12 shrink-0 items-center gap-2 border-b border-border px-3">
                <NavigationLink
                    to="/conversations"
                    aria_label=back_label
                    class=Signal::derive(|| SIDEBAR_ICON_BUTTON_CLASS.to_string())
                >
                    {LUCIDE_ARROW_LEFT.view_with(SvgProps {
                        size: Some("18".into()),
                        ..Default::default()
                    })}
                </NavigationLink>
                <h1 class="min-w-0 truncate text-sm font-medium text-contrast">{title}</h1>
            </header>
            <div class="min-h-0 flex-1"></div>
        </div>
    }
}


