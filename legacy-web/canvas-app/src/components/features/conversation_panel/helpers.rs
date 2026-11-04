//! Port of `conversation-panel-list-helpers.ts`.

use std::collections::{HashMap, HashSet};

use crate::api::conversation::adapter::{get_display_conversation_tags, AUTOMATION_NAME_TAG_KEY, AUTOMATION_TAG_KEYS};
use crate::api::conversation::types::AppConversation;
use crate::utils::locale_compare;

pub const GROUP_CONVERSATIONS_PREVIEW_LIMIT: usize = 5;
pub const UNNAMED_AUTOMATION_FACET: &str = "__unnamed__";
pub const MAX_PAGES_PER_LOAD_MORE_CLICK: usize = 3;

/// `Date.parse(iso)` in ms; `None` for invalid strings.
pub fn date_parse(iso: &str) -> Option<f64> {
    if iso.is_empty() {
        return None;
    }
    let ms = js_sys::Date::parse(iso);
    ms.is_finite().then_some(ms)
}

pub fn parse_conversation_time_ms(iso: &str) -> f64 {
    date_parse(iso).unwrap_or(0.0)
}

pub fn partition_by_cutoff(items: &[AppConversation], cutoff_ms: f64, now_ms: f64) -> (Vec<AppConversation>, Vec<AppConversation>) {
    let cutoff = now_ms - cutoff_ms;
    let mut recent = Vec::new();
    let mut older = Vec::new();
    for item in items {
        match date_parse(&item.updated_at) {
            Some(t) if t < cutoff => older.push(item.clone()),
            _ => recent.push(item.clone()),
        }
    }
    (recent, older)
}

pub struct GroupPreview {
    pub visible: Vec<AppConversation>,
    pub is_preview_truncated: bool,
    pub is_showing_all: bool,
}

pub fn get_group_conversation_preview(
    conversations: &[AppConversation],
    expanded: bool,
    active_conversation_id: Option<&str>,
    discovery_ids: Option<&HashSet<String>>,
) -> GroupPreview {
    let limit = GROUP_CONVERSATIONS_PREVIEW_LIMIT;
    let mut pool: Vec<AppConversation> = match discovery_ids {
        None => conversations.to_vec(),
        Some(ids) => conversations.iter().filter(|c| ids.contains(&c.id)).cloned().collect(),
    };
    if discovery_ids.is_some() {
        if let Some(active) = active_conversation_id {
            if !pool.iter().any(|c| c.id == active) {
                if let Some(c) = conversations.iter().find(|c| c.id == active) {
                    pool.push(c.clone());
                }
            }
        }
    }
    let collapsed_visible: Vec<AppConversation> = if pool.len() <= limit {
        pool
    } else {
        let active_index = active_conversation_id.and_then(|a| pool.iter().position(|c| c.id == a));
        match active_index {
            Some(i) if i >= limit => {
                let mut v = pool[..limit - 1].to_vec();
                v.push(pool[i].clone());
                v
            }
            _ => pool[..limit].to_vec(),
        }
    };
    let hides = collapsed_visible.len() < conversations.len();
    if expanded {
        return GroupPreview {
            visible: conversations.to_vec(),
            is_preview_truncated: hides,
            is_showing_all: true,
        };
    }
    GroupPreview {
        visible: collapsed_visible,
        is_preview_truncated: hides,
        is_showing_all: !hides,
    }
}

pub fn resolve_pinned_conversations(pinned_ids: &[String], conversations: &[AppConversation]) -> Vec<AppConversation> {
    let by_id: HashMap<&str, &AppConversation> = conversations.iter().map(|c| (c.id.as_str(), c)).collect();
    pinned_ids.iter().filter_map(|id| by_id.get(id.as_str()).map(|c| (*c).clone())).collect()
}

pub fn filter_out_pinned_conversations(conversations: &[AppConversation], pinned_ids: &[String]) -> Vec<AppConversation> {
    if pinned_ids.is_empty() {
        return conversations.to_vec();
    }
    let set: HashSet<&str> = pinned_ids.iter().map(String::as_str).collect();
    conversations.iter().filter(|c| !set.contains(c.id.as_str())).cloned().collect()
}

pub fn is_automation_conversation(c: &AppConversation) -> bool {
    if c.trigger.as_deref() == Some("automation") {
        return true;
    }
    let Some(tags) = &c.tags else { return false };
    AUTOMATION_TAG_KEYS.iter().any(|k| tags.get(*k).is_some_and(|v| !v.is_empty()))
}

pub fn get_automation_name_facet(c: &AppConversation) -> String {
    c.tags
        .as_ref()
        .and_then(|t| t.get(AUTOMATION_NAME_TAG_KEY))
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| UNNAMED_AUTOMATION_FACET.to_string())
}

pub fn collect_automation_name_facets(conversations: &[AppConversation]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut has_unnamed = false;
    for c in conversations.iter().filter(|c| is_automation_conversation(c)) {
        let facet = get_automation_name_facet(c);
        if facet == UNNAMED_AUTOMATION_FACET {
            has_unnamed = true;
        } else if !names.contains(&facet) {
            names.push(facet);
        }
    }
    names.sort_by(|a, b| locale_compare(a, b));
    if has_unnamed {
        names.push(UNNAMED_AUTOMATION_FACET.into());
    }
    names
}

pub fn apply_automation_conversation_filter(
    conversations: &[AppConversation],
    mode: &str,
    selected: &[String],
    available: &[String],
) -> Vec<AppConversation> {
    match mode {
        "all" => conversations.to_vec(),
        "hide-automations" => conversations.iter().filter(|c| !is_automation_conversation(c)).cloned().collect(),
        _ => {
            let effective: HashSet<&String> = selected.iter().filter(|n| available.contains(n)).collect();
            conversations
                .iter()
                .filter(|c| {
                    is_automation_conversation(c)
                        && (effective.is_empty() || effective.contains(&get_automation_name_facet(c)))
                })
                .cloned()
                .collect()
        }
    }
}

pub fn collect_tag_facets(conversations: &[AppConversation]) -> Vec<String> {
    let mut facets: Vec<String> = Vec::new();
    for c in conversations {
        for (k, v) in get_display_conversation_tags(c.tags.as_ref()) {
            let f = format!("{k}={v}");
            if !facets.contains(&f) {
                facets.push(f);
            }
        }
    }
    facets.sort_by(|a, b| locale_compare(a, b));
    facets
}

pub fn format_tag_facet_label(facet: &str) -> String {
    facet.strip_suffix('=').unwrap_or(facet).to_string()
}

pub fn apply_tag_conversation_filter(conversations: &[AppConversation], selected: &[String], available: &[String]) -> Vec<AppConversation> {
    let effective: HashSet<&String> = selected.iter().filter(|f| available.contains(f)).collect();
    if effective.is_empty() {
        return conversations.to_vec();
    }
    conversations
        .iter()
        .filter(|c| {
            get_display_conversation_tags(c.tags.as_ref())
                .iter()
                .any(|(k, v)| effective.contains(&format!("{k}={v}")))
        })
        .cloned()
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GroupLaunchRepository {
    pub name: String,
    pub git_provider: String,
    pub branch: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationGroupLaunch {
    pub working_dir: Option<String>,
    pub repository: Option<GroupLaunchRepository>,
}

fn build_group_launch(id: &str, local: bool, conversations: &[AppConversation]) -> ConversationGroupLaunch {
    if local {
        if let Some(dir) = id.strip_prefix("ws:") {
            return ConversationGroupLaunch {
                working_dir: Some(dir.into()),
                repository: None,
            };
        }
        return ConversationGroupLaunch::default();
    }
    if let Some(name) = id.strip_prefix("repo:") {
        let sample = conversations.first();
        return ConversationGroupLaunch {
            working_dir: None,
            repository: Some(GroupLaunchRepository {
                name: name.into(),
                git_provider: sample.and_then(|s| s.git_provider.clone()).unwrap_or_else(|| "github".into()),
                branch: Some(sample.and_then(|s| s.selected_branch.clone()).unwrap_or_else(|| "main".into())),
            }),
        };
    }
    ConversationGroupLaunch::default()
}

pub fn sort_conversations_by_field(items: &[AppConversation], field: &str) -> Vec<AppConversation> {
    let mut v = items.to_vec();
    let key = |c: &AppConversation| {
        parse_conversation_time_ms(if field == "created" { &c.created_at } else { &c.updated_at })
    };
    // Array.prototype.sort is stable; so is sort_by.
    v.sort_by(|a, b| key(b).partial_cmp(&key(a)).unwrap_or(std::cmp::Ordering::Equal));
    v
}

fn normalize_path(p: &str) -> String {
    p.trim().trim_end_matches('/').to_string()
}

fn workspace_group(c: &AppConversation) -> (String, String) {
    let normalized = c.selected_workspace.as_deref().map(normalize_path).unwrap_or_default();
    if normalized.is_empty() {
        return ("__none_workspace".into(), String::new());
    }
    let label = normalized.split('/').filter(|s| !s.is_empty()).last().unwrap_or(&normalized).to_string();
    (format!("ws:{normalized}"), label)
}

fn repository_group(c: &AppConversation) -> (String, String) {
    let normalized = c.selected_repository.as_deref().map(normalize_path).unwrap_or_default();
    if normalized.is_empty() {
        return ("__none_repo".into(), String::new());
    }
    let parts: Vec<&str> = normalized.split('/').filter(|s| !s.is_empty()).collect();
    let raw = parts.last().copied().unwrap_or(&normalized);
    let label = raw.strip_suffix(".git").unwrap_or(raw).to_string();
    (format!("repo:{normalized}"), label)
}

fn group_identity(c: &AppConversation, local: bool) -> (String, String) {
    if local {
        workspace_group(c)
    } else {
        repository_group(c)
    }
}

pub fn get_group_discovery_conversation_ids(
    items: &[AppConversation],
    page_by_id: &HashMap<String, usize>,
    local: bool,
    force_include: Option<&str>,
) -> HashSet<String> {
    let resolved: Vec<(String, String, usize)> = items
        .iter()
        .map(|c| (c.id.clone(), group_identity(c, local).0, page_by_id.get(&c.id).copied().unwrap_or(0)))
        .collect();
    let mut discovery_page: HashMap<String, usize> = HashMap::new();
    for (_, g, page) in &resolved {
        let e = discovery_page.entry(g.clone()).or_insert(*page);
        if *page < *e {
            *e = *page;
        }
    }
    let mut ids: HashSet<String> = resolved
        .iter()
        .filter(|(_, g, page)| discovery_page.get(g) == Some(page))
        .map(|(id, _, _)| id.clone())
        .collect();
    if let Some(f) = force_include {
        if items.iter().any(|c| c.id == f) {
            ids.insert(f.to_string());
        }
    }
    ids
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConversationGroup {
    pub id: String,
    pub label: String,
    pub conversations: Vec<AppConversation>,
    pub launch: ConversationGroupLaunch,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KnownWorkspace {
    pub name: String,
    pub path: String,
}

pub fn group_conversations(
    items: &[AppConversation],
    local: bool,
    sort_field: &str,
    empty_workspace: &str,
    empty_repository: &str,
    known_workspaces: &[KnownWorkspace],
) -> Vec<ConversationGroup> {
    let mut order: Vec<String> = Vec::new();
    let mut by_id: HashMap<String, (String, Vec<AppConversation>)> = HashMap::new();
    if local {
        for ws in known_workspaces {
            let n = normalize_path(&ws.path);
            if !n.is_empty() {
                let id = format!("ws:{n}");
                if !by_id.contains_key(&id) {
                    order.push(id.clone());
                }
                by_id.insert(id, (ws.name.clone(), vec![]));
            }
        }
    }
    for c in items {
        let (id, raw_label) = group_identity(c, local);
        let label = match id.as_str() {
            "__none_workspace" => empty_workspace.to_string(),
            "__none_repo" => empty_repository.to_string(),
            _ => raw_label,
        };
        match by_id.get_mut(&id) {
            Some(bucket) => bucket.1.push(c.clone()),
            None => {
                order.push(id.clone());
                by_id.insert(id, (label, vec![c.clone()]));
            }
        }
    }
    let mut groups: Vec<ConversationGroup> = order
        .into_iter()
        .map(|id| {
            let (label, convs) = by_id.remove(&id).unwrap();
            let conversations = sort_conversations_by_field(&convs, sort_field);
            let launch = build_group_launch(&id, local, &conversations);
            ConversationGroup { id, label, conversations, launch }
        })
        .collect();
    let order_key = |g: &ConversationGroup| {
        g.conversations.iter().fold(0f64, |m, c| {
            m.max(parse_conversation_time_ms(if sort_field == "created" { &c.created_at } else { &c.updated_at }))
        })
    };
    groups.sort_by(|a, b| order_key(b).partial_cmp(&order_key(a)).unwrap_or(std::cmp::Ordering::Equal));
    groups
}

pub fn apply_group_folder_order<T: Clone>(groups: &[T], id_of: impl Fn(&T) -> &str, order: &[String]) -> Vec<T> {
    if order.is_empty() {
        return groups.to_vec();
    }
    let mut ordered = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for id in order {
        if let Some(g) = groups.iter().find(|g| id_of(g) == id) {
            ordered.push(g.clone());
            seen.insert(id.clone());
        }
    }
    for g in groups {
        if !seen.contains(id_of(g)) {
            ordered.push(g.clone());
        }
    }
    ordered
}

pub fn move_group_folder_order(order: &[String], group_ids: &[String], active: &str, target: &str, before: bool) -> Vec<String> {
    if active == target {
        return order.to_vec();
    }
    let effective: Vec<String> = apply_group_folder_order(group_ids, |s: &String| s.as_str(), order);
    let (Some(from), Some(_)) = (effective.iter().position(|i| i == active), effective.iter().position(|i| i == target)) else {
        return order.to_vec();
    };
    let mut next = effective.clone();
    next.remove(from);
    let adjusted = next.iter().position(|i| i == target).unwrap();
    let insert = if before { adjusted } else { adjusted + 1 };
    next.insert(insert, active.to_string());
    next
}

/// `uniqueById` — keep the first occurrence of each id.
pub fn unique_by_id(items: Vec<AppConversation>) -> Vec<AppConversation> {
    let mut seen = HashSet::new();
    items.into_iter().filter(|c| seen.insert(c.id.clone())).collect()
}

