//! Ports of `conversation-panel-preferences-store.ts`,
//! `pinned-conversations-store.ts` and `archived-conversations-store.ts`.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use super::persist::Persisted;

pub const OLDER_CONVERSATION_CUTOFFS: &[&str] = &["1h", "1d", "7d", "30d"];
pub const DEFAULT_OLDER_CONVERSATION_CUTOFF: &str = "7d";

pub fn is_older_conversation_cutoff(value: &str) -> bool {
    OLDER_CONVERSATION_CUTOFFS.contains(&value)
}

pub fn older_conversation_cutoff_ms(cutoff: &str) -> f64 {
    match cutoff {
        "1h" => 60.0 * 60.0 * 1000.0,
        "1d" => 24.0 * 60.0 * 60.0 * 1000.0,
        "30d" => 30.0 * 24.0 * 60.0 * 60.0 * 1000.0,
        _ => 7.0 * 24.0 * 60.0 * 60.0 * 1000.0,
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PanelPreferences {
    pub show_older_conversations: bool,
    pub older_conversation_cutoff: String,
    pub show_archived_conversations: bool,
    pub show_repo_branch_metadata: bool,
    pub show_llm_profiles: bool,
    pub show_tags_metadata: bool,
    pub show_hover_metadata: bool,
    /// `"grouped" | "chronological"`
    pub organize_mode: String,
    /// `"created" | "updated"`
    pub conversation_sort: String,
    /// `"all" | "relevant"`
    pub thread_scope: String,
    /// `"all" | "hide-automations" | "only-automations"`
    pub automation_filter_mode: String,
    pub selected_automation_names: Vec<String>,
    pub selected_tag_facets: Vec<String>,
    pub group_folder_order: Vec<String>,
}

impl Default for PanelPreferences {
    fn default() -> Self {
        Self {
            organize_mode: "chronological".into(),
            conversation_sort: "updated".into(),
            thread_scope: "all".into(),
            show_older_conversations: true,
            show_repo_branch_metadata: false,
            show_llm_profiles: false,
            show_tags_metadata: true,
            show_hover_metadata: true,
            older_conversation_cutoff: DEFAULT_OLDER_CONVERSATION_CUTOFF.into(),
            show_archived_conversations: false,
            automation_filter_mode: "all".into(),
            selected_automation_names: vec![],
            selected_tag_facets: vec![],
            group_folder_order: vec![],
        }
    }
}

/// `DEFAULT_LAYOUT_SETTINGS`.
pub fn default_layout_settings() -> PanelPreferences {
    PanelPreferences::default()
}

pub fn preferences() -> &'static Persisted<PanelPreferences> {
    static S: OnceLock<Persisted<PanelPreferences>> = OnceLock::new();
    S.get_or_init(|| {
        let p: Persisted<PanelPreferences> = Persisted::load("conversation-panel-preferences", 0);
        // partialize: an unknown cutoff is normalised on read.
        if !is_older_conversation_cutoff(&p.get_untracked().older_conversation_cutoff) {
            p.update(|s| s.older_conversation_cutoff = DEFAULT_OLDER_CONVERSATION_CUTOFF.into());
        }
        p
    })
}

pub fn set_automation_filter_mode(value: &str) {
    preferences().update(|s| {
        s.automation_filter_mode = value.into();
        if value != "only-automations" {
            s.selected_automation_names.clear();
        }
    });
}

pub fn toggle_automation_name(name: &str) {
    preferences().update(|s| {
        if let Some(i) = s.selected_automation_names.iter().position(|n| n == name) {
            s.selected_automation_names.remove(i);
        } else {
            s.selected_automation_names.push(name.into());
        }
    });
}

pub fn toggle_tag_facet(facet: &str) {
    preferences().update(|s| {
        if let Some(i) = s.selected_tag_facets.iter().position(|n| n == facet) {
            s.selected_tag_facets.remove(i);
        } else {
            s.selected_tag_facets.push(facet.into());
        }
    });
}

pub fn clear_filter_selections() {
    preferences().update(|s| {
        s.selected_tag_facets.clear();
        s.selected_automation_names.clear();
    });
}

pub fn set_older_conversation_cutoff(value: &str) {
    preferences().update(|s| {
        s.older_conversation_cutoff = if is_older_conversation_cutoff(value) {
            value.into()
        } else {
            DEFAULT_OLDER_CONVERSATION_CUTOFF.into()
        }
    });
}

// ── pinned / archived ───────────────────────────────────────────────────────

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PinnedState {
    pub pins_by_backend_id: BTreeMap<String, Vec<String>>,
}

pub fn pinned() -> &'static Persisted<PinnedState> {
    static S: OnceLock<Persisted<PinnedState>> = OnceLock::new();
    S.get_or_init(|| Persisted::load("pinned-conversations", 0))
}

/// Reactive pins for a backend.
pub fn pinned_ids(backend_id: &str) -> Vec<String> {
    pinned().with(|s| s.pins_by_backend_id.get(backend_id).cloned().unwrap_or_default())
}

pub fn pin_conversation(backend_id: &str, id: &str) {
    let current = pinned().with(|s| s.pins_by_backend_id.get(backend_id).cloned().unwrap_or_default());
    if current.iter().any(|i| i == id) {
        return;
    }
    pinned().update(|s| {
        let mut next = vec![id.to_string()];
        next.extend(current);
        s.pins_by_backend_id.insert(backend_id.into(), next);
    });
}

pub fn unpin_conversation(backend_id: &str, id: &str) {
    let current = pinned().get_untracked().pins_by_backend_id.get(backend_id).cloned().unwrap_or_default();
    if !current.iter().any(|i| i == id) {
        return;
    }
    pinned().update(|s| {
        s.pins_by_backend_id
            .insert(backend_id.into(), current.into_iter().filter(|i| i != id).collect());
    });
}

pub fn toggle_pin(backend_id: &str, id: &str) {
    let is_pinned = pinned()
        .get_untracked()
        .pins_by_backend_id
        .get(backend_id)
        .is_some_and(|p| p.iter().any(|i| i == id));
    if is_pinned {
        unpin_conversation(backend_id, id);
    } else {
        pin_conversation(backend_id, id);
    }
}

pub fn prune_missing_pinned(backend_id: &str, existing: &[String]) {
    let current = pinned().get_untracked().pins_by_backend_id.get(backend_id).cloned().unwrap_or_default();
    let pruned: Vec<String> = current.iter().filter(|i| existing.contains(i)).cloned().collect();
    if pruned.len() == current.len() {
        return;
    }
    pinned().update(|s| {
        s.pins_by_backend_id.insert(backend_id.into(), pruned);
    });
}

pub const ARCHIVED_CONVERSATIONS_STORAGE_KEY: &str = "archived-conversations";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchivedState {
    pub archives_by_backend_id: BTreeMap<String, Vec<String>>,
}

pub fn archived() -> &'static Persisted<ArchivedState> {
    static S: OnceLock<Persisted<ArchivedState>> = OnceLock::new();
    S.get_or_init(|| Persisted::load(ARCHIVED_CONVERSATIONS_STORAGE_KEY, 0))
}

pub fn archived_ids(backend_id: &str) -> Vec<String> {
    archived().with(|s| s.archives_by_backend_id.get(backend_id).cloned().unwrap_or_default())
}

pub fn archive_conversation(backend_id: &str, id: &str) {
    let current = archived().get_untracked().archives_by_backend_id.get(backend_id).cloned().unwrap_or_default();
    if current.iter().any(|i| i == id) {
        return;
    }
    archived().update(|s| {
        let mut next = vec![id.to_string()];
        next.extend(current);
        s.archives_by_backend_id.insert(backend_id.into(), next);
    });
}

pub fn remove_archived_conversation(backend_id: &str, id: &str) {
    let current = archived().get_untracked().archives_by_backend_id.get(backend_id).cloned().unwrap_or_default();
    if !current.iter().any(|i| i == id) {
        return;
    }
    archived().update(|s| {
        s.archives_by_backend_id
            .insert(backend_id.into(), current.into_iter().filter(|i| i != id).collect());
    });
}
