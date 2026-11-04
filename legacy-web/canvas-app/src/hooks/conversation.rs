//! Conversation mutations (`use-download-conversation.ts`, …).

use crate::api::conversation::service;
use crate::components::toast::display_error_toast;
use crate::i18n::{t_untracked, t_with_untracked};
use crate::query::{use_mutation, Mutation, MutationOptions};
use crate::utils::api_error_message::retrieve_axios_error_message;

/// `useDownloadConversation()`.
pub fn use_download_conversation() -> Mutation<String, ()> {
    use_mutation(
        MutationOptions::new(|conversation_id: String| async move {
            crate::services::tracking::track("download_trajectory_button_clicked");
            let blob = service::download_conversation(&conversation_id).await?;
            crate::utils::download_blob(&blob, &format!("conversation_{conversation_id}.zip"));
            Ok(())
        })
        .key(serde_json::json!(["conversations", "download"]))
        .disable_toast()
        .on_error(|error, _| {
            let msg = retrieve_axios_error_message(error);
            let msg = if msg.is_empty() { t_untracked("ERROR$GENERIC") } else { msg };
            display_error_toast(Some(&t_with_untracked("CONVERSATION$DOWNLOAD_ERROR", &[("error", msg)])));
        }),
    )
}
