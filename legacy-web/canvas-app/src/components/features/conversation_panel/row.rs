//! Conversation row wrapper: links a `ConversationCard` into the router and
//! wires the panel's shared callbacks (delete, stop, rename, pin, archive).

use leptos::prelude::*;

use super::card::{CardCallbacks, CardData, ConversationCard};
use crate::api::conversation::types::AppConversation;
use crate::components::shared::navigation_link::NavigationLink;
use crate::hooks::backend::backend_scoped_path;
use crate::cn;

#[derive(Clone)]
pub struct PanelRowContext {
    pub active_conversation_id: Signal<Option<String>>,
    pub pinned_ids: Signal<Vec<String>>,
    pub archived_ids: Signal<Vec<String>>,
    pub show_repository_metadata: Signal<bool>,
    pub show_llm_profiles: Signal<bool>,
    pub show_tags: Signal<bool>,
    pub on_delete: Callback<(String, String)>,
    pub on_archive: Callback<(String, String)>,
    pub on_unarchive: Callback<String>,
    pub on_stop: Callback<String>,
    pub on_rename: Callback<(String, String)>,
    pub on_toggle_pin: Callback<String>,
}

fn row_context() -> PanelRowContext {
    use_context::<PanelRowContext>().expect("PanelRowContext is provided by ConversationPanel")
}

#[component]
pub fn ConversationRow(
    conversation: AppConversation,
    #[prop(optional)] in_pinned_section: bool,
) -> impl IntoView {
    let ctx = row_context();
    let data = CardData::from_conversation(&conversation);
    let id = data.conversation_id.clone();
    let is_pinned = ctx.pinned_ids.get_untracked().iter().any(|p| p == &id);
    let is_archived = ctx.archived_ids.get_untracked().iter().any(|a| a == &id);
    let id_for_active = id.clone();
    let ctx_for_active = ctx.clone();
    let is_active = Memo::new(move |_| {
        ctx_for_active
            .active_conversation_id
            .get()
            .as_deref()
            == Some(id_for_active.as_str())
    });
    let context_menu_open = RwSignal::new(false);
    let id_for_delete = id.clone();
    let title = data.title.clone();
    let on_delete = Some(Callback::new({
        let ctx = ctx.clone();
        let id = id_for_delete.clone();
        let title = title.clone();
        move |_| ctx.on_delete.run((id.clone(), title.clone()))
    }));
    let id_for_archive = id.clone();
    let title_for_archive = data.title.clone();
    let ctx_for_archive = ctx.clone();
    let on_archive = (!is_archived).then(|| {
        Callback::new(move |_| {
            ctx_for_archive
                .on_archive
                .run((id_for_archive.clone(), title_for_archive.clone()))
        })
    });
    let id_for_unarchive = id.clone();
    let ctx_for_unarchive = ctx.clone();
    let on_unarchive = is_archived.then(|| {
        Callback::new(move |_| ctx_for_unarchive.on_unarchive.run(id_for_unarchive.clone()))
    });
    let id_for_stop = id.clone();
    let ctx_for_stop = ctx.clone();
    let on_stop = Some(Callback::new(move |_| {
        ctx_for_stop.on_stop.run(id_for_stop.clone())
    }));
    let id_for_rename = id.clone();
    let ctx_for_rename = ctx.clone();
    let on_change_title = Some(Callback::new(move |new_title: String| {
        ctx_for_rename
            .on_rename
            .run((id_for_rename.clone(), new_title))
    }));
    let id_for_pin = id.clone();
    let ctx_for_pin = ctx.clone();
    let on_toggle_pin = Some(Callback::new(move |_| {
        ctx_for_pin.on_toggle_pin.run(id_for_pin.clone())
    }));
    let callbacks = CardCallbacks {
        on_delete,
        on_archive,
        on_unarchive,
        on_stop,
        on_change_title,
        on_edit_tags: None,
        on_toggle_pin,
        on_context_menu_toggle: Some(Callback::new(move |open: bool| context_menu_open.set(open))),
        on_click: None,
    };
    let link_to = backend_scoped_path(&format!("/conversations/{id}"));
    let link_class = move || {
        cn!(
            "block rounded-md transition-colors",
            (context_menu_open.get(), "bg-surface"),
            (!context_menu_open.get() && is_active.get(), "bg-surface"),
            (!context_menu_open.get() && !is_active.get(), "hover:bg-surface")
        )
    };
    view! {
        <NavigationLink to=link_to class=Signal::derive(link_class)>
            <ConversationCard
                data=data
                callbacks=callbacks
                context_menu_open=Signal::derive(move || context_menu_open.get())
                is_active=Signal::derive(move || is_active.get())
                show_repository_metadata=ctx.show_repository_metadata.get_untracked()
                show_llm_profiles=ctx.show_llm_profiles.get_untracked()
                show_tags=ctx.show_tags.get_untracked()
                is_archived=is_archived
                is_pinned=is_pinned
                always_show_pin_icon=is_pinned && !in_pinned_section
            />
        </NavigationLink>
    }
}

