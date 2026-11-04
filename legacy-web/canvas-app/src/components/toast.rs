//! Toasts — a port of `react-hot-toast` 2.6 (store, timers, stacking offsets,
//! enter/exit animations, icons) plus the app's `custom-toast-handlers.tsx`.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

use leptos::prelude::*;
use wasm_bindgen::{closure::Closure, JsCast};

use crate::i18n::t_untracked;
use crate::icons::{SvgProps, LUCIDE_CIRCLE_X};
use crate::utils::base_path::build_agent_canvas_path;
use crate::utils::user_facing_error::{is_backend_request_timeout_message, is_cors_or_network_error_message};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastType {
    Blank,
    Error,
    Success,
    Loading,
    Custom,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ToastIcon {
    /// Type-based default icon.
    Default,
    /// `icon: null`.
    None,
    /// `icon: "⚠️"` (string icons animate in).
    Text(String),
}

/// The message rendered inside the toast.
#[derive(Clone)]
pub enum ToastContent {
    Text(String),
    /// `<ErrorToastContent message=… />`.
    Error(String),
    /// Success message with a trailing link.
    TextWithLink { message: String, label: String, href: String },
    /// Arbitrary view factory (`toast.custom` / JSX messages).
    View(Arc<dyn Fn() -> AnyView + Send + Sync>),
}

impl PartialEq for ToastContent {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (ToastContent::Text(a), ToastContent::Text(b)) | (ToastContent::Error(a), ToastContent::Error(b)) => a == b,
            (
                ToastContent::TextWithLink { message: a, label: b, href: c },
                ToastContent::TextWithLink { message: x, label: y, href: z },
            ) => a == x && b == y && c == z,
            (ToastContent::View(a), ToastContent::View(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

#[derive(Clone, PartialEq)]
pub struct Toast {
    pub id: String,
    pub kind: ToastType,
    pub content: ToastContent,
    pub icon: ToastIcon,
    pub duration: f64,
    pub created_at: f64,
    pub visible: bool,
    pub dismissed: bool,
    pub pause_duration: f64,
    pub height: Option<f64>,
    pub style: Vec<(&'static str, String)>,
    pub remove_delay: f64,
}

#[derive(Clone, Default)]
struct Store {
    toasts: Vec<Toast>,
    paused_at: Option<f64>,
}

const TOAST_LIMIT: usize = 20;
const REMOVE_DELAY: f64 = 1000.0;
const GUTTER: f64 = 8.0;

fn store() -> &'static ArcRwSignal<Store> {
    static STORE: OnceLock<ArcRwSignal<Store>> = OnceLock::new();
    STORE.get_or_init(|| ArcRwSignal::new(Store::default()))
}

fn next_id() -> String {
    thread_local! { static N: RefCell<u64> = const { RefCell::new(0) }; }
    N.with(|n| {
        *n.borrow_mut() += 1;
        n.borrow().to_string()
    })
}

fn prefers_reduced_motion() -> bool {
    thread_local! { static R: RefCell<Option<bool>> = const { RefCell::new(None) }; }
    R.with(|r| {
        *r.borrow_mut().get_or_insert_with(|| {
            web_sys::window()
                .and_then(|w| w.match_media("(prefers-reduced-motion: reduce)").ok().flatten())
                .map(|m| m.matches())
                .unwrap_or(true)
        })
    })
}

fn default_duration(kind: ToastType) -> f64 {
    match kind {
        ToastType::Success => 2000.0,
        ToastType::Loading => f64::INFINITY,
        _ => 4000.0,
    }
}

pub struct ToastOptions {
    pub id: Option<String>,
    pub duration: Option<f64>,
    pub icon: ToastIcon,
    pub style: Vec<(&'static str, String)>,
}

impl Default for ToastOptions {
    fn default() -> Self {
        Self {
            id: None,
            duration: None,
            icon: ToastIcon::Default,
            style: toast_style(),
        }
    }
}

/// `TOAST_STYLE` from custom-toast-handlers.tsx.
fn toast_style() -> Vec<(&'static str, String)> {
    vec![
        ("background", "var(--oh-color-tertiary)".into()),
        ("border", "1px solid var(--oh-border-input)".into()),
        ("color", "#fff".into()),
        ("border-radius", "var(--oh-radius)".into()),
        ("max-width", "400px".into()),
        ("word-break", "break-word".into()),
        ("overflow-wrap", "anywhere".into()),
        ("white-space", "pre-wrap".into()),
    ]
}

fn error_toast_style() -> Vec<(&'static str, String)> {
    let mut s = toast_style();
    for slot in s.iter_mut() {
        if slot.0 == "color" {
            slot.1 = "var(--oh-muted)".into();
        }
    }
    s
}

/// `toast(message, opts)` / `toast.success` / …; returns the id.
pub fn show(kind: ToastType, content: ToastContent, opts: ToastOptions) -> String {
    let id = opts.id.unwrap_or_else(next_id);
    let toast = Toast {
        id: id.clone(),
        kind,
        content,
        icon: opts.icon,
        duration: opts.duration.unwrap_or_else(|| default_duration(kind)),
        created_at: js_sys::Date::now(),
        visible: true,
        dismissed: false,
        pause_duration: 0.0,
        height: None,
        style: opts.style,
        remove_delay: REMOVE_DELAY,
    };
    store().update(|s| {
        if let Some(existing) = s.toasts.iter_mut().find(|t| t.id == toast.id) {
            *existing = Toast {
                height: existing.height,
                ..toast
            };
        } else {
            s.toasts.insert(0, toast);
            s.toasts.truncate(TOAST_LIMIT);
        }
    });
    id
}

pub fn dismiss(id: Option<&str>) {
    store().update(|s| {
        for t in s.toasts.iter_mut() {
            if id.is_none_or(|i| i == t.id) {
                t.dismissed = true;
                t.visible = false;
            }
        }
    });
}

pub fn remove(id: Option<&str>) {
    store().update(|s| match id {
        Some(i) => s.toasts.retain(|t| t.id != i),
        None => s.toasts.clear(),
    });
}

// ── custom-toast-handlers.tsx ───────────────────────────────────────────────

/// Port of `calculateToastDuration`.
pub fn calculate_toast_duration(message: Option<&str>, min: f64, max: f64) -> f64 {
    let Some(m) = message.filter(|m| !m.is_empty()) else {
        return min;
    };
    let chars_per_second = 200.0 * 5.0 / 60.0;
    let reading = (m.encode_utf16().count() as f64 / chars_per_second) * 1000.0;
    (reading * 1.5).max(min).min(max)
}

fn show_error_toast(message: String) {
    let duration = calculate_toast_duration(Some(&message), 4000.0, 10000.0);
    show(
        ToastType::Blank,
        ToastContent::Error(message),
        ToastOptions {
            duration: Some(duration),
            icon: ToastIcon::None,
            style: error_toast_style(),
            ..Default::default()
        },
    );
}

/// `displayErrorToast`.
pub fn display_error_toast(error: Option<&str>) {
    let mut message = error.filter(|e| !e.is_empty()).map(str::to_string).unwrap_or_else(|| t_untracked("STATUS$ERROR"));
    if is_cors_or_network_error_message(Some(&message)) {
        message = t_untracked("ERROR$CORS_OR_NETWORK");
    } else if is_backend_request_timeout_message(Some(&message)) {
        message = t_untracked("ERROR$BACKEND_REQUEST_TIMEOUT");
    }
    show_error_toast(message);
}

/// `displayApiErrorToast`.
pub fn display_api_error_toast(error: &crate::api::error::ApiError, fallback: &str) {
    use crate::utils::api_error_message::{get_api_or_connection_error_message, has_api_error_response};
    let message = get_api_or_connection_error_message(error, fallback);
    if has_api_error_response(error) {
        show_error_toast(message);
    } else {
        display_error_toast(Some(&message));
    }
}

pub fn display_success_toast(message: &str) {
    let duration = calculate_toast_duration(Some(message), 5000.0, 10000.0);
    show(
        ToastType::Success,
        ToastContent::Text(message.to_string()),
        ToastOptions {
            duration: Some(duration),
            ..Default::default()
        },
    );
}

pub fn display_success_toast_with_link(message: &str, label: &str, href: &str) {
    let duration = calculate_toast_duration(Some(&format!("{message} {label}")), 5000.0, 10000.0);
    show(
        ToastType::Success,
        ToastContent::TextWithLink {
            message: message.into(),
            label: label.into(),
            href: build_agent_canvas_path(href),
        },
        ToastOptions {
            duration: Some(duration),
            ..Default::default()
        },
    );
}

pub fn display_warning_toast(message: &str) {
    let duration = calculate_toast_duration(Some(message), 6000.0, 10000.0);
    show(
        ToastType::Blank,
        ToastContent::Text(message.to_string()),
        ToastOptions {
            duration: Some(duration),
            icon: ToastIcon::Text("⚠️".into()),
            ..Default::default()
        },
    );
}

/// QueryCache error toasts are de-duplicated for 3 s per message.
pub fn show_deduplicated_error(message: String) {
    thread_local! { static SHOWN: RefCell<HashSet<String>> = RefCell::new(HashSet::new()); }
    let message = if message.is_empty() { t_untracked("ERROR$GENERIC") } else { message };
    let fresh = SHOWN.with(|s| s.borrow_mut().insert(message.clone()));
    if !fresh {
        return;
    }
    display_error_toast(Some(&message));
    let m = message.clone();
    crate::utils::timers::set_timeout(3000, move || {
        SHOWN.with(|s| s.borrow_mut().remove(&m));
    });
}

// ── rendering ───────────────────────────────────────────────────────────────

const TOAST_CSS: &str = r#"
.oh-rht-active{z-index:9999}.oh-rht-active>*{pointer-events:auto}
.oh-rht-bar{display:flex;align-items:center;background:#fff;color:#363636;line-height:1.3;will-change:transform;box-shadow:0 3px 10px rgba(0, 0, 0, 0.1), 0 3px 3px rgba(0, 0, 0, 0.05);max-width:350px;pointer-events:auto;padding:8px 10px;border-radius:8px}
.oh-rht-msg{display:flex;justify-content:center;margin:4px 10px;color:inherit;flex:1 1 auto;white-space:pre-line}
.oh-rht-icon-wrap{position:relative;display:flex;justify-content:center;align-items:center;min-width:20px;min-height:20px}
.oh-rht-icon-abs{position:absolute}
.oh-rht-loader{width:12px;height:12px;box-sizing:border-box;border:2px solid;border-radius:100%;border-color:#e0e0e0;border-right-color:#616161;animation:oh-rht-rotate 1s linear infinite}
.oh-rht-check{width:20px;opacity:0;height:20px;border-radius:10px;background:#61d345;position:relative;transform:rotate(45deg);animation:oh-rht-circle 0.3s cubic-bezier(0.175, 0.885, 0.32, 1.275) forwards;animation-delay:100ms}
.oh-rht-check:after{content:'';box-sizing:border-box;animation:oh-rht-checkmark 0.2s ease-out forwards;opacity:0;animation-delay:200ms;position:absolute;border-right:2px solid;border-bottom:2px solid;border-color:#fff;bottom:6px;left:6px;height:10px;width:6px}
.oh-rht-error{width:20px;opacity:0;height:20px;border-radius:10px;background:#ff4b4b;position:relative;transform:rotate(45deg);animation:oh-rht-circle 0.3s cubic-bezier(0.175, 0.885, 0.32, 1.275) forwards;animation-delay:100ms}
.oh-rht-error:after,.oh-rht-error:before{content:'';animation:oh-rht-first-line 0.15s ease-out forwards;animation-delay:150ms;position:absolute;border-radius:3px;opacity:0;background:#fff;bottom:9px;left:4px;height:2px;width:12px}
.oh-rht-error:before{animation:oh-rht-second-line 0.15s ease-out forwards;animation-delay:180ms;transform:rotate(90deg)}
.oh-rht-emoji{position:relative;transform:scale(0.6);opacity:0.4;min-width:20px;animation:oh-rht-enter-emoji 0.3s 0.12s cubic-bezier(0.175, 0.885, 0.32, 1.275) forwards}
@keyframes oh-rht-rotate{from{transform:rotate(0deg)}to{transform:rotate(360deg)}}
@keyframes oh-rht-circle{from{transform:scale(0) rotate(45deg);opacity:0}to{transform:scale(1) rotate(45deg);opacity:1}}
@keyframes oh-rht-checkmark{0%{height:0;width:0;opacity:0}40%{height:0;width:6px;opacity:1}100%{opacity:1;height:10px}}
@keyframes oh-rht-first-line{from{transform:scale(0);opacity:0}to{transform:scale(1);opacity:1}}
@keyframes oh-rht-second-line{from{transform:scale(0) rotate(90deg);opacity:0}to{transform:scale(1) rotate(90deg);opacity:1}}
@keyframes oh-rht-enter-emoji{from{transform:scale(0.6);opacity:0.4}to{transform:scale(1);opacity:1}}
@keyframes oh-rht-enter-top{0% {transform: translate3d(0,-200%,0) scale(.6); opacity:.5;}100% {transform: translate3d(0,0,0) scale(1); opacity:1;}}
@keyframes oh-rht-exit-top{0% {transform: translate3d(0,0,-1px) scale(1); opacity:1;}100% {transform: translate3d(0,-150%,-1px) scale(.6); opacity:0;}}
@keyframes oh-rht-fade-in{0%{opacity:0;} 100%{opacity:1;}}
@keyframes oh-rht-fade-out{0%{opacity:1;} 100%{opacity:0;}}
"#;

fn inject_css() {
    let Some(doc) = web_sys::window().and_then(|w| w.document()) else { return };
    if doc.get_element_by_id("oh-rht-styles").is_some() {
        return;
    }
    let style = doc.create_element("style").unwrap();
    style.set_id("oh-rht-styles");
    style.set_text_content(Some(TOAST_CSS));
    if let Some(head) = doc.head() {
        let _ = head.append_child(&style);
    }
}

fn style_string(pairs: &[(&'static str, String)]) -> String {
    pairs.iter().map(|(k, v)| format!("{k}: {v};")).collect::<Vec<_>>().join(" ")
}

#[component]
fn ErrorToastContent(message: String) -> impl IntoView {
    let content_ref = NodeRef::<leptos::html::Span>::new();
    let multi_line = RwSignal::new(false);
    Effect::new(move |_| {
        let Some(el) = content_ref.get() else { return };
        let el: web_sys::HtmlElement = el.unchecked_into();
        let update = {
            let el = el.clone();
            move || {
                let window = web_sys::window().unwrap();
                let line_height = window
                    .get_computed_style(&el)
                    .ok()
                    .flatten()
                    .and_then(|s| s.get_property_value("line-height").ok())
                    .and_then(|v| v.trim_end_matches("px").parse::<f64>().ok());
                match line_height {
                    Some(lh) if lh > 0.0 => {
                        let _ = multi_line.try_set(el.get_bounding_client_rect().height() > lh * 1.5);
                    }
                    _ => {
                        let _ = multi_line.try_set(false);
                    }
                }
            }
        };
        update();
        let cb = Closure::<dyn FnMut()>::new(update);
        let observer = web_sys::ResizeObserver::new(cb.as_ref().unchecked_ref()).unwrap();
        observer.observe(&el);
        let keep = send_wrapper::SendWrapper::new((observer, cb));
        on_cleanup(move || keep.0.disconnect());
    });
    view! {
        <div class=move || crate::cn!("flex min-w-0 gap-2", if multi_line.get() { "items-start" } else { "items-center" })>
            {LUCIDE_CIRCLE_X.view_with(SvgProps {
                class: "h-4 w-4 shrink-0".into(),
                stroke_width: Some("2".into()),
                attrs: vec![("aria-hidden".into(), "true".into()), ("style".into(), "color: var(--oh-status-error);".into())],
                ..Default::default()
            })}
            <span node_ref=content_ref class="min-w-0 flex-1 text-sm leading-5 [word-break:break-word] [overflow-wrap:anywhere]">
                {message}
            </span>
        </div>
    }
}

fn render_content(content: &ToastContent) -> AnyView {
    match content.clone() {
        ToastContent::Text(text) => view! {
            <span class="[word-break:break-word] [overflow-wrap:anywhere]">{text}</span>
        }
        .into_any(),
        ToastContent::Error(message) => view! { <ErrorToastContent message=message /> }.into_any(),
        ToastContent::TextWithLink { message, label, href } => view! {
            <span class="[word-break:break-word] [overflow-wrap:anywhere]">
                {message}" "<a class="underline hover:no-underline" href=href>{label}</a>
            </span>
        }
        .into_any(),
        ToastContent::View(f) => f(),
    }
}

fn render_icon(toast: &Toast) -> AnyView {
    match (&toast.icon, toast.kind) {
        (ToastIcon::Text(t), _) => view! { <div class="oh-rht-emoji">{t.clone()}</div> }.into_any(),
        (ToastIcon::None, _) | (ToastIcon::Default, ToastType::Blank) => ().into_any(),
        (ToastIcon::Default, kind) => view! {
            <div class="oh-rht-icon-wrap">
                <div class="oh-rht-loader"></div>
                {(kind != ToastType::Loading).then(|| view! {
                    <div class="oh-rht-icon-abs">
                        <div class=if kind == ToastType::Error { "oh-rht-error" } else { "oh-rht-check" }></div>
                    </div>
                })}
            </div>
        }
        .into_any(),
    }
}

fn calculate_offset(toasts: &[Toast], id: &str) -> f64 {
    let measured: Vec<&Toast> = toasts.iter().filter(|t| t.height.is_some()).collect();
    let Some(index) = measured.iter().position(|t| t.id == id) else {
        return 0.0;
    };
    let before = measured.iter().take(index).filter(|t| t.visible).count();
    measured
        .iter()
        .filter(|t| t.visible)
        .take(before)
        .map(|t| t.height.unwrap_or(0.0) + GUTTER)
        .sum()
}

/// `<Toaster toastOptions={TOAST_OPTIONS} />` (position top-right).
#[component]
pub fn Toaster() -> impl IntoView {
    inject_css();
    let timers: Arc<std::sync::Mutex<HashMap<String, i32>>> = Arc::new(std::sync::Mutex::new(HashMap::new()));

    // Auto-dismiss timers (re-armed whenever the store changes, like the hook's effect).
    Effect::new(move |prev: Option<Vec<i32>>| {
        let window = web_sys::window().unwrap();
        for handle in prev.unwrap_or_default() {
            window.clear_timeout_with_handle(handle);
        }
        let s = store().get();
        if s.paused_at.is_some() {
            return vec![];
        }
        let now = js_sys::Date::now();
        let mut handles = Vec::new();
        for t in &s.toasts {
            if !t.duration.is_finite() {
                continue;
            }
            let remaining = t.duration + t.pause_duration - (now - t.created_at);
            if remaining < 0.0 {
                if t.visible {
                    let id = t.id.clone();
                    crate::utils::timers::queue_microtask(move || dismiss(Some(&id)));
                }
                continue;
            }
            let id = t.id.clone();
            let cb = Closure::once_into_js(move || dismiss(Some(&id)));
            if let Ok(h) = window.set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), remaining as i32) {
                handles.push(h);
            }
        }
        handles
    });

    // Removal after the exit animation.
    let removal = timers.clone();
    Effect::new(move |_| {
        let s = store().get();
        let mut map = removal.lock().unwrap();
        for t in &s.toasts {
            if t.dismissed {
                if !map.contains_key(&t.id) {
                    let id = t.id.clone();
                    let id2 = id.clone();
                    let r2 = removal.clone();
                    let cb = Closure::once_into_js(move || {
                        r2.lock().unwrap().remove(&id2);
                        remove(Some(&id2));
                    });
                    if let Ok(h) = web_sys::window()
                        .unwrap()
                        .set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), t.remove_delay as i32)
                    {
                        map.insert(id, h);
                    }
                }
            } else if let Some(h) = map.remove(&t.id) {
                web_sys::window().unwrap().clear_timeout_with_handle(h);
            }
        }
    });

    let start_pause = move |_| store().update(|s| s.paused_at = Some(js_sys::Date::now()));
    let end_pause = move |_| {
        store().update(|s| {
            if let Some(p) = s.paused_at.take() {
                let delta = js_sys::Date::now() - p;
                for t in s.toasts.iter_mut() {
                    t.pause_duration += delta;
                }
            }
        })
    };

    let ids = move || store().with(|s| s.toasts.iter().map(|t| t.id.clone()).collect::<Vec<_>>());

    view! {
        <div
            data-rht-toaster=""
            style="position: fixed; z-index: 9999; top: 16px; left: 16px; right: 16px; bottom: 16px; pointer-events: none;"
            on:mouseenter=start_pause
            on:mouseleave=end_pause
        >
            <For each=ids key=|id| id.clone() let:id>
                <ToastItem id=id />
            </For>
        </div>
    }
}

#[component]
fn ToastItem(id: String) -> impl IntoView {
    let node = NodeRef::<leptos::html::Div>::new();
    let id_for_toast = id.clone();
    let toast = Memo::new(move |_| store().with(|s| s.toasts.iter().find(|t| t.id == id_for_toast).cloned()));
    let id_for_offset = id.clone();
    let offset = Memo::new(move |_| store().with(|s| calculate_offset(&s.toasts, &id_for_offset)));

    // Height tracking (MutationObserver on the wrapper, like `onHeightUpdate`).
    let id_for_height = id.clone();
    Effect::new(move |_| {
        let Some(el) = node.get() else { return };
        let el: web_sys::HtmlElement = el.unchecked_into();
        let id = id_for_height.clone();
        let measure = {
            let el = el.clone();
            move || {
                let h = el.get_bounding_client_rect().height();
                let unchanged = store().with_untracked(|s| s.toasts.iter().any(|t| t.id == id && t.height == Some(h)));
                if unchanged {
                    return;
                }
                store().update(|s| {
                    if let Some(t) = s.toasts.iter_mut().find(|t| t.id == id) {
                        if t.height != Some(h) {
                            t.height = Some(h);
                        }
                    }
                });
            }
        };
        measure();
        let cb = Closure::<dyn FnMut()>::new(measure);
        let observer = web_sys::MutationObserver::new(cb.as_ref().unchecked_ref()).unwrap();
        let init = web_sys::MutationObserverInit::new();
        init.set_subtree(true);
        init.set_child_list(true);
        init.set_character_data(true);
        let _ = observer.observe_with_options(&el, &init);
        let keep = send_wrapper::SendWrapper::new((observer, cb));
        on_cleanup(move || keep.0.disconnect());
    });

    let wrapper_style = move || {
        let transition = if prefers_reduced_motion() {
            String::new()
        } else {
            "transition: all 230ms cubic-bezier(.21,1.02,.73,1); ".into()
        };
        format!(
            "left: 0px; right: 0px; display: flex; position: absolute; {transition}transform: translateY({}px); top: 0px; justify-content: flex-end;",
            offset.get()
        )
    };

    view! {
        <div
            node_ref=node
            class=move || if toast.get().is_some_and(|t| t.visible) { "oh-rht-active" } else { "" }
            style=wrapper_style
        >
            {move || toast.get().map(|t| {
                let anim = if t.height.is_some() {
                    let (enter, exit) = if prefers_reduced_motion() {
                        ("oh-rht-fade-in", "oh-rht-fade-out")
                    } else {
                        ("oh-rht-enter-top", "oh-rht-exit-top")
                    };
                    if t.visible {
                        format!("animation: {enter} 0.35s cubic-bezier(.21,1.02,.73,1) forwards;")
                    } else {
                        format!("animation: {exit} 0.4s forwards cubic-bezier(.06,.71,.55,1);")
                    }
                } else {
                    "opacity: 0;".to_string()
                };
                let style = format!("{anim} {}", style_string(&t.style));
                view! {
                    <div class="oh-rht-bar" style=style>
                        {render_icon(&t)}
                        <div class="oh-rht-msg" role="status" aria-live="polite">
                            {render_content(&t.content)}
                        </div>
                    </div>
                }
            })}
        </div>
    }
}
