//! Ports of `conversation-tag-display.ts`, `conversation-tag-icons.ts`,
//! `conversation-tag-chips.tsx` and `conversation-card-meta-chip.ts`.

use leptos::prelude::*;
use wasm_bindgen::JsCast;

use crate::components::shared::portal::Portal;
use crate::i18n::{t, t_with};
use crate::icons::*;

pub const META_CHIP: &str = "inline-flex max-w-full min-w-0 shrink-0 items-center gap-0.5 rounded-sm bg-surface-raised px-1 py-px text-[10px] leading-4 text-muted";
pub const META_CHIP_ICON_SLOT: &str = "inline-flex h-4 w-3 shrink-0 items-center justify-center [&_svg]:block";
pub const META_CHIP_ICON: &str = "h-3 w-3";

pub const TAG_CHIP_VALUE_MAX_LENGTH: usize = 14;
pub const TAG_CHIP_GAP_PX: f64 = 4.0;
pub const TAG_CHIP_OVERFLOW_WIDTH_PX: f64 = 36.0;

pub fn get_conversation_tag_label_kind(key: &str) -> &'static str {
    match key.trim().to_lowercase().as_str() {
        "git_provider" => "git",
        "repo_name" | "repo" | "repository" => "repo",
        "selected_branch" | "branch" => "branch",
        "archiveworkspacepath" | "workspace" | "working_dir" => "workspace",
        "appmode" | "app_mode" | "mode" => "app_mode",
        "worktools" | "work_tools" | "tools" => "work_tools",
        "workwsid" | "work_wsid" | "wsid" | "workspace_id" => "work_wsid",
        _ => "other",
    }
}

pub fn humanize_conversation_tag_key(key: &str) -> String {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let mut words = String::new();
    let mut last_space = false;
    for c in trimmed.chars() {
        let c = if c == '_' || c == '-' { ' ' } else { c };
        if c.is_whitespace() {
            if !last_space {
                words.push(' ');
            }
            last_space = true;
        } else {
            words.push(c);
            last_space = false;
        }
    }
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => words,
    }
}

pub fn get_conversation_tag_label(key: &str) -> String {
    match get_conversation_tag_label_kind(key) {
        "git" => t("CONVERSATION_PANEL$PREVIEW_GIT"),
        "repo" => t("CONVERSATION_PANEL$PREVIEW_REPO"),
        "branch" => t("CONVERSATION_PANEL$PREVIEW_BRANCH"),
        "workspace" => t("CONVERSATION_PANEL$PREVIEW_WORKSPACE"),
        "app_mode" => t("CONVERSATION_PANEL$PREVIEW_APP_MODE"),
        "work_tools" => t("CONVERSATION_PANEL$PREVIEW_WORK_TOOLS"),
        "work_wsid" => t("CONVERSATION_PANEL$PREVIEW_WORK_WSID"),
        _ => humanize_conversation_tag_key(key),
    }
}

pub fn format_conversation_tag_tooltip(key: &str, value: &str) -> String {
    let label = get_conversation_tag_label(key);
    if value.is_empty() {
        label
    } else {
        format!("{label}: {value}")
    }
}

pub fn truncate_tag_chip_value(value: &str, max: usize) -> String {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() <= max {
        return value.to_string();
    }
    if max <= 1 {
        return "…".into();
    }
    let mut s: String = chars[..max - 1].iter().collect();
    s.push('…');
    s
}

pub fn compute_visible_tag_chip_count(widths: &[f64], container_width: f64) -> usize {
    if widths.is_empty() {
        return 0;
    }
    if container_width <= 0.0 {
        return widths.len();
    }
    let mut used = 0.0;
    for (i, w) in widths.iter().enumerate() {
        let gap = if i > 0 { TAG_CHIP_GAP_PX } else { 0.0 };
        let remaining = widths.len() - i - 1;
        let reserve = if remaining > 0 { TAG_CHIP_OVERFLOW_WIDTH_PX + TAG_CHIP_GAP_PX } else { 0.0 };
        if used + gap + w + reserve > container_width {
            return i;
        }
        used += gap + w;
    }
    widths.len()
}

/// `getConversationTagIcon(key, value)`.
pub fn get_conversation_tag_icon(key: &str, value: &str) -> SvgIcon {
    let k = key.trim().to_lowercase();
    let v = value.trim().to_lowercase();
    let key_icon = |k: &str| -> Option<SvgIcon> {
        Some(match k {
            "origin" => LUCIDE_WAYPOINTS,
            "source" => LUCIDE_LINK_2,
            "git_provider" => RI_FA6_FA_GITHUB,
            "owner" | "user" | "author" | "assignee" => LUCIDE_CIRCLE_USER_ROUND,
            "env" | "environment" => LUCIDE_CLOUD_COG,
            "repo" | "repository" | "repo_name" => LUCIDE_FOLDER_GIT_2,
            "branch" | "selected_branch" => LUCIDE_GIT_BRANCH,
            "archiveworkspacepath" | "workspace" | "working_dir" => LUCIDE_FOLDER,
            "team" => LUCIDE_USERS_ROUND,
            "org" | "organization" => LUCIDE_BUILDING_2,
            "channel" => LUCIDE_HASH,
            "email" => LUCIDE_MAILS,
            "automation" => LUCIDE_ZAP,
            "webhook" => LUCIDE_WEBHOOK,
            "agent" => LUCIDE_BOT,
            "project" => LUCIDE_SQUARE_KANBAN,
            "ticket" | "issue" => LUCIDE_TICKET,
            "pr" | "pull_request" => LUCIDE_GIT_PULL_REQUEST,
            "priority" => LUCIDE_FLAG,
            "status" => LUCIDE_ID_CARD,
            "id" => LUCIDE_KEY_ROUND,
            "integration" => LUCIDE_PLUG,
            "appmode" | "app_mode" | "mode" => LUCIDE_LAYERS,
            "worktools" | "work_tools" | "tools" => LUCIDE_WRENCH,
            "workwsid" | "work_wsid" | "wsid" | "workspace_id" => LUCIDE_FOLDER_KEY,
            _ => return None,
        })
    };
    if matches!(k.as_str(), "origin" | "source" | "git_provider") {
        let source = match v.as_str() {
            "slack" => Some(SLACK),
            "discord" => Some(LUCIDE_MESSAGES_SQUARE),
            "github" => Some(RI_FA6_FA_GITHUB),
            "gitlab" => Some(RI_FA6_FA_GITLAB),
            "bitbucket" | "bitbucket_data_center" => Some(RI_FA6_FA_BITBUCKET),
            "azure_devops" => Some(LUCIDE_GIT_BRANCH),
            "email" | "mail" => Some(LUCIDE_MAILS),
            "api" => Some(LUCIDE_PLUG),
            "webhook" => Some(LUCIDE_WEBHOOK),
            "automation" => Some(LUCIDE_ZAP),
            "review" => Some(LUCIDE_GIT_PULL_REQUEST),
            "linear" => Some(LUCIDE_SQUARE_KANBAN),
            "web" | "ui" | "canvas" => Some(LUCIDE_GLOBE_2),
            _ => None,
        };
        return source.or_else(|| key_icon(&k)).unwrap_or(LUCIDE_TAG);
    }
    if matches!(k.as_str(), "appmode" | "app_mode" | "mode") {
        let mode = match v.as_str() {
            "work" => Some(LUCIDE_BRIEFCASE),
            "personal" | "home" | "private" => Some(LUCIDE_HOUSE),
            _ => None,
        };
        return mode.or_else(|| key_icon(&k)).unwrap_or(LUCIDE_LAYERS);
    }
    key_icon(&k).unwrap_or(LUCIDE_TAG)
}

fn tag_icon_slot(icon: SvgIcon, key_name: Option<&str>, test_id: Option<&str>) -> impl IntoView {
    let mut attrs = vec![("aria-hidden".to_string(), "true".to_string())];
    if let Some(t) = test_id {
        attrs.insert(0, ("data-testid".into(), t.into()));
    }
    if let Some(k) = key_name {
        attrs.insert(attrs.len() - 1, ("data-tag-key".into(), k.into()));
    }
    view! {
        <span class=META_CHIP_ICON_SLOT aria-hidden="true">
            {icon.view_with(SvgProps { class: META_CHIP_ICON.into(), attrs, ..Default::default() })}
        </span>
    }
}

fn chip_label(key: &str, value: &str) -> String {
    format_conversation_tag_tooltip(key, &truncate_tag_chip_value(value, TAG_CHIP_VALUE_MAX_LENGTH))
}

#[component]
pub fn ConversationTagChips(#[prop(into)] tags: Signal<Vec<(String, String)>>) -> impl IntoView {
    let container_ref = NodeRef::<leptos::html::Div>::new();
    let measure_ref = NodeRef::<leptos::html::Div>::new();
    let trigger_ref = NodeRef::<leptos::html::Button>::new();
    let popover_ref = NodeRef::<leptos::html::Div>::new();
    let visible_count = RwSignal::new(tags.get_untracked().len());
    let overflow_open = RwSignal::new(false);
    let popover_box = RwSignal::new(None::<(f64, f64)>);

    let recompute = move || {
        let (Some(container), Some(measure)) = (container_ref.get_untracked(), measure_ref.get_untracked()) else {
            return;
        };
        let children = measure.children();
        let widths: Vec<f64> = (0..children.length())
            .filter_map(|i| children.item(i))
            .filter_map(|c| c.dyn_into::<web_sys::HtmlElement>().ok())
            .map(|c| c.offset_width() as f64)
            .collect();
        let _ = visible_count.try_set(compute_visible_tag_chip_count(&widths, container.client_width() as f64));
    };

    // Recompute when tags/language change (after the measure row re-renders).
    Effect::new(move |_| {
        tags.track();
        crate::i18n::language();
        overflow_open.set(false);
        let handle = crate::utils::timers::request_animation_frame(recompute);
        on_cleanup(move || crate::utils::timers::cancel_animation_frame(handle));
    });

    Effect::new(move |_| {
        let Some(container) = container_ref.get() else { return };
        let cb = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(recompute);
        let observer = web_sys::ResizeObserver::new(cb.as_ref().unchecked_ref()).unwrap();
        observer.observe(&container);
        let keep = send_wrapper::SendWrapper::new((observer, cb));
        on_cleanup(move || keep.0.disconnect());
    });

    let measure_popover = move || {
        let Some(trigger) = trigger_ref.get_untracked() else { return };
        let rect = trigger.get_bounding_client_rect();
        let window = web_sys::window().unwrap();
        let inner_w = window.inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(0.0);
        let gutter = 8.0;
        let width = 256.0;
        let mut left = rect.left();
        if left + width > inner_w - gutter {
            left = gutter.max(inner_w - gutter - width);
        }
        popover_box.set(Some((rect.bottom() + 4.0, left)));
    };

    Effect::new(move |_| {
        if !overflow_open.get() {
            popover_box.set(None);
            return;
        }
        measure_popover();
        let cb = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(measure_popover);
        let window = web_sys::window().unwrap();
        let _ = window.add_event_listener_with_callback("resize", cb.as_ref().unchecked_ref());
        let _ = window.add_event_listener_with_callback_and_bool("scroll", cb.as_ref().unchecked_ref(), true);
        let down = wasm_bindgen::closure::Closure::<dyn FnMut(web_sys::MouseEvent)>::new(move |e: web_sys::MouseEvent| {
            let target = e.target().and_then(|t| t.dyn_into::<web_sys::Node>().ok());
            let inside = |el: Option<web_sys::Element>| el.zip(target.as_ref()).is_some_and(|(el, t)| el.contains(Some(t)));
            if inside(trigger_ref.get_untracked().map(|e| e.into())) || inside(popover_ref.get_untracked().map(|e| e.into())) {
                return;
            }
            overflow_open.set(false);
        });
        let key = wasm_bindgen::closure::Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(move |e: web_sys::KeyboardEvent| {
            if e.key() == "Escape" {
                overflow_open.set(false);
            }
        });
        let document = window.document().unwrap();
        let _ = document.add_event_listener_with_callback("mousedown", down.as_ref().unchecked_ref());
        let _ = document.add_event_listener_with_callback("keydown", key.as_ref().unchecked_ref());
        let keep = send_wrapper::SendWrapper::new((cb, down, key));
        on_cleanup(move || {
            let window = web_sys::window().unwrap();
            let document = window.document().unwrap();
            let (cb, down, key) = &*keep;
            let _ = window.remove_event_listener_with_callback("resize", cb.as_ref().unchecked_ref());
            let _ = window.remove_event_listener_with_callback_and_bool("scroll", cb.as_ref().unchecked_ref(), true);
            let _ = document.remove_event_listener_with_callback("mousedown", down.as_ref().unchecked_ref());
            let _ = document.remove_event_listener_with_callback("keydown", key.as_ref().unchecked_ref());
        });
    });

    let stop = |e: web_sys::MouseEvent| e.stop_propagation();

    view! {
        <Show when=move || !tags.with(Vec::is_empty)>
            <div data-testid="conversation-card-tag-chips" class="relative min-w-0 w-full">
                <div
                    node_ref=measure_ref
                    aria-hidden="true"
                    class="pointer-events-none fixed top-0 -left-2500 z-[-1] flex flex-nowrap items-center gap-1 opacity-0"
                >
                    {move || tags.get().into_iter().map(|(k, v)| view! {
                        <span class=META_CHIP>
                            {tag_icon_slot(get_conversation_tag_icon(&k, &v), Some(&k), None)}
                            <span class="truncate leading-4">{chip_label(&k, &v)}</span>
                        </span>
                    }).collect_view()}
                </div>
                <div
                    node_ref=container_ref
                    data-testid="conversation-card-tag-row"
                    class="flex w-full min-w-0 max-w-full flex-nowrap items-center gap-1 overflow-hidden"
                >
                    {move || {
                        let all = tags.get();
                        let count = visible_count.get().min(all.len());
                        all[..count].iter().map(|(k, v)| view! {
                            <span data-testid="conversation-card-tag-chip" title=format_conversation_tag_tooltip(k, v) class=META_CHIP>
                                {tag_icon_slot(get_conversation_tag_icon(k, v), Some(k), Some("conversation-card-tag-chip-icon"))}
                                <span class="truncate leading-4">{chip_label(k, v)}</span>
                            </span>
                        }).collect_view()
                    }}
                    {move || {
                        let hidden = tags.with(Vec::len).saturating_sub(visible_count.get());
                        (hidden > 0).then(|| view! {
                            <button
                                node_ref=trigger_ref
                                type="button"
                                data-testid="conversation-card-tag-overflow"
                                aria-expanded=move || overflow_open.get().to_string()
                                aria-haspopup="dialog"
                                aria-label=t_with("CONVERSATION$TAGS_OVERFLOW_ARIA", &[("count", hidden.to_string())])
                                on:mousedown=stop
                                on:click=move |e: web_sys::MouseEvent| {
                                    e.prevent_default();
                                    e.stop_propagation();
                                    overflow_open.update(|o| *o = !*o);
                                }
                                class=crate::cn!(META_CHIP, "shrink-0 self-center hover:bg-interactive-hover hover:text-foreground")
                            >
                                <span class="inline-flex h-4 w-0 shrink-0" aria-hidden="true"></span>
                                <span class="leading-4">{format!("+{hidden}")}</span>
                            </button>
                        })
                    }}
                </div>
                <Show when=move || overflow_open.get() && popover_box.get().is_some()>
                    <Portal>
                        <div
                            node_ref=popover_ref
                            role="dialog"
                            data-testid="conversation-card-tag-overflow-popover"
                            class="z-[9999] min-w-[10rem] max-w-[16rem] rounded-md border border-border-subtle bg-surface p-2 shadow-lg"
                            style=move || {
                                let (top, left) = popover_box.get().unwrap_or_default();
                                format!("position: fixed; top: {top}px; left: {left}px;")
                            }
                            on:mousedown=stop
                            on:click=|e: web_sys::MouseEvent| {
                                e.prevent_default();
                                e.stop_propagation();
                            }
                        >
                            <dl class="m-0 flex flex-col gap-1">
                                {move || {
                                    let all = tags.get();
                                    let count = visible_count.get().min(all.len());
                                    all[count..].iter().map(|(k, v)| view! {
                                        <div data-testid="conversation-card-tag-overflow-row" class="grid grid-cols-[minmax(0,auto)_minmax(0,1fr)] gap-x-2 text-[10px] leading-4">
                                            <dt class="m-0 inline-flex min-w-0 items-center gap-1 whitespace-normal break-words text-muted">
                                                {tag_icon_slot(get_conversation_tag_icon(k, v), None, None)}
                                                <span class="min-w-0 whitespace-normal break-words leading-4">{get_conversation_tag_label(k)}</span>
                                            </dt>
                                            <dd class="m-0 whitespace-normal break-words text-left leading-4 text-foreground" title=v.clone()>{v.clone()}</dd>
                                        </div>
                                    }).collect_view()
                                }}
                            </dl>
                        </div>
                    </Portal>
                </Show>
            </div>
        </Show>
    }
}

