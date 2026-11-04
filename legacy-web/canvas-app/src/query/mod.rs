//! A port of the TanStack Query (v5) semantics the original app relies on:
//! keyed cache entries, `staleTime`/`gcTime`, retries with the app's jittered
//! backoff, refetch on mount / window focus / interval, prefix invalidation,
//! `setQueryData`, mutations and infinite queries — plus the app's global
//! `QueryCache`/`MutationCache` callbacks (`query-client-config.ts`).

pub mod keys;
mod mutation;
mod infinite;

pub use infinite::{use_infinite_query, InfiniteQuery, InfiniteQueryOptions, Page};
pub use mutation::{use_is_mutating, use_mutation, Mutation, MutationOptions};

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::future::Future;
use std::marker::PhantomData;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;

use leptos::prelude::*;
use serde_json::Value;
use wasm_bindgen::JsCast;

use crate::api::error::ApiError;

pub type AnyData = Arc<dyn Any + Send + Sync>;
pub type BoxFut<T> = Pin<Box<dyn Future<Output = T>>>;
type Fetcher = Rc<dyn Fn() -> BoxFut<Result<AnyData, ApiError>>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Pending,
    Error,
    Success,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FetchStatus {
    Fetching,
    Idle,
}

/// `retry` option.
#[derive(Clone)]
pub enum Retry {
    Count(u32),
    Never,
    Custom(Rc<dyn Fn(u32, &ApiError) -> bool>),
}

impl Default for Retry {
    fn default() -> Self {
        Retry::Count(3)
    }
}

impl Retry {
    fn should_retry(&self, failure_count: u32, error: &ApiError) -> bool {
        match self {
            Retry::Count(n) => failure_count < *n,
            Retry::Never => false,
            Retry::Custom(f) => f(failure_count, error),
        }
    }
}

/// `meta` fields the global callbacks read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Meta {
    pub disable_toast: bool,
    pub backend_id: Option<String>,
}

/// `getQueryRetryDelay`: jittered exponential backoff (×2 on 429), 30 s cap.
pub fn default_retry_delay(attempt: u32, error: &ApiError) -> f64 {
    let multiplier = if error.status() == Some(429) { 2.0 } else { 1.0 };
    let capped = (1000.0 * multiplier * 2f64.powi(attempt as i32)).min(30_000.0);
    (capped * (0.5 + js_sys::Math::random() * 0.5)).round()
}

pub fn now() -> f64 {
    js_sys::Date::now()
}

#[derive(Clone)]
pub struct QueryState {
    pub data: Option<AnyData>,
    pub data_updated_at: f64,
    pub error: Option<ApiError>,
    pub error_updated_at: f64,
    pub failure_count: u32,
    pub status: Status,
    pub fetch_status: FetchStatus,
    pub is_invalidated: bool,
}

impl Default for QueryState {
    fn default() -> Self {
        Self {
            data: None,
            data_updated_at: 0.0,
            error: None,
            error_updated_at: 0.0,
            failure_count: 0,
            status: Status::Pending,
            fetch_status: FetchStatus::Idle,
            is_invalidated: false,
        }
    }
}

struct Entry {
    key: Value,
    state: QueryState,
    trigger: ArcTrigger,
    observers: usize,
    gc_time: f64,
    gc_timer: Option<i32>,
    /// Bumped per fetch so stale completions are dropped.
    fetch_id: u64,
    fetcher: Option<Fetcher>,
    retry: Retry,
    retry_delay: Option<Rc<dyn Fn(u32, &ApiError) -> f64>>,
    meta: Meta,
    stale_time: f64,
    refetch_on_window_focus: bool,
    enabled_observers: usize,
}

impl Entry {
    fn new(key: Value) -> Self {
        Self {
            key,
            state: QueryState::default(),
            trigger: ArcTrigger::new(),
            observers: 0,
            gc_time: 5.0 * 60.0 * 1000.0,
            gc_timer: None,
            fetch_id: 0,
            fetcher: None,
            retry: Retry::default(),
            retry_delay: None,
            meta: Meta::default(),
            stale_time: 0.0,
            refetch_on_window_focus: true,
            enabled_observers: 0,
        }
    }

    fn is_stale(&self, stale_time: f64) -> bool {
        self.state.is_invalidated
            || self.state.data.is_none()
            || (stale_time.is_finite() && self.state.data_updated_at + stale_time <= now())
    }
}

thread_local! {
    static CACHE: RefCell<HashMap<String, Entry>> = RefCell::new(HashMap::new());
    static FOCUS_LISTENER: RefCell<bool> = const { RefCell::new(false) };
}

pub fn hash_key(key: &Value) -> String {
    key.to_string()
}

/// `partialMatchKey`: `prefix` matches when every element is deep-equal.
pub fn key_matches(key: &Value, prefix: &Value) -> bool {
    match (key.as_array(), prefix.as_array()) {
        (Some(k), Some(p)) => p.len() <= k.len() && p.iter().zip(k.iter()).all(|(a, b)| partial_deep_equal(b, a)),
        _ => key == prefix,
    }
}

/// TanStack `partialMatchKey` object semantics: objects match when every key
/// of the filter matches.
fn partial_deep_equal(value: &Value, filter: &Value) -> bool {
    match (value, filter) {
        (Value::Object(v), Value::Object(f)) => f.iter().all(|(k, fv)| v.get(k).is_some_and(|vv| partial_deep_equal(vv, fv))),
        _ => value == filter,
    }
}

fn with_entry<R>(hash: &str, key: &Value, f: impl FnOnce(&mut Entry) -> R) -> R {
    CACHE.with(|c| {
        let mut cache = c.borrow_mut();
        let entry = cache.entry(hash.to_string()).or_insert_with(|| Entry::new(key.clone()));
        f(entry)
    })
}

fn with_existing<R>(hash: &str, f: impl FnOnce(&mut Entry) -> R) -> Option<R> {
    CACHE.with(|c| c.borrow_mut().get_mut(hash).map(f))
}

fn notify(hash: &str) {
    let trigger = with_existing(hash, |e| e.trigger.clone());
    if let Some(t) = trigger {
        t.notify();
    }
}

fn schedule_gc(hash: &str) {
    let hash_owned = hash.to_string();
    let gc_time = with_existing(hash, |e| e.gc_time).unwrap_or(300_000.0);
    if !gc_time.is_finite() {
        return;
    }
    let cb = wasm_bindgen::closure::Closure::once_into_js(move || {
        CACHE.with(|c| {
            let mut cache = c.borrow_mut();
            if cache.get(&hash_owned).is_some_and(|e| e.observers == 0 && e.state.fetch_status == FetchStatus::Idle) {
                cache.remove(&hash_owned);
            }
        });
    });
    let timer = web_sys::window()
        .unwrap()
        .set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), gc_time.min(i32::MAX as f64) as i32)
        .ok();
    with_existing(hash, |e| {
        if let Some(t) = e.gc_timer.take() {
            web_sys::window().unwrap().clear_timeout_with_handle(t);
        }
        e.gc_timer = timer;
    });
}

fn sleep(ms: f64) -> impl Future<Output = ()> {
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        let _ = web_sys::window()
            .unwrap()
            .set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms as i32);
    });
    async move {
        let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
    }
}

/// Global `QueryCache.onError`: 401 handling + de-duplicated error toasts.
fn on_query_error(key: &Value, meta: &Meta, error: &ApiError) {
    let is_auth_query = key.get(0).and_then(Value::as_str) == Some("user")
        && key.get(1).and_then(Value::as_str) == Some("authenticated");
    if !is_auth_query && error.status() == Some(401) {
        invalidate_queries(&serde_json::json!(["user", "authenticated"]));
    }
    if !meta.disable_toast && !is_active_cloud_backend_auth_error(error) {
        let message = crate::utils::api_error_message::retrieve_axios_error_message(error);
        crate::components::toast::show_deduplicated_error(message);
    }
}

fn is_active_cloud_backend_auth_error(error: &ApiError) -> bool {
    if !error.is_axios_error() || error.status() != Some(401) {
        return false;
    }
    let active = crate::api::backend_registry::active_store::get_active_backend().backend;
    if !active.is_cloud() {
        return false;
    }
    match error {
        ApiError::Axios { url: Some(url), .. } => url.starts_with(active.host.trim_end_matches('/')),
        _ => true,
    }
}

/// Runs (or joins) a fetch for `hash`. Returns once the fetch settles.
async fn run_fetch(hash: String) {
    let Some((fetcher, key, fetch_id)) = with_existing(&hash, |e| {
        if e.state.fetch_status == FetchStatus::Fetching {
            return None;
        }
        let fetcher = e.fetcher.clone()?;
        e.fetch_id += 1;
        e.state.fetch_status = FetchStatus::Fetching;
        e.state.failure_count = 0;
        Some((fetcher, e.key.clone(), e.fetch_id))
    })
    .flatten() else {
        return;
    };
    notify(&hash);

    let mut attempt: u32 = 0;
    loop {
        let result = fetcher().await;
        // A newer fetch (or a cancel/removal) superseded this one.
        if with_existing(&hash, |e| e.fetch_id) != Some(fetch_id) {
            return;
        }
        match result {
            Ok(data) => {
                let meta = with_existing(&hash, |e| {
                    e.state.data = Some(data);
                    e.state.data_updated_at = now();
                    e.state.error = None;
                    e.state.status = Status::Success;
                    e.state.fetch_status = FetchStatus::Idle;
                    e.state.is_invalidated = false;
                    e.state.failure_count = 0;
                    e.meta.clone()
                });
                if let Some(id) = meta.and_then(|m| m.backend_id) {
                    crate::api::backend_registry::health::record_backend_success(&id);
                }
                notify(&hash);
                break;
            }
            Err(error) => {
                attempt += 1;
                let (retry, delay_fn, meta) = with_existing(&hash, |e| {
                    e.state.failure_count = attempt;
                    (e.retry.clone(), e.retry_delay.clone(), e.meta.clone())
                })
                .unwrap_or((Retry::Never, None, Meta::default()));
                if retry.should_retry(attempt - 1, &error) {
                    notify(&hash);
                    let delay = delay_fn.map_or_else(|| default_retry_delay(attempt - 1, &error), |f| f(attempt - 1, &error));
                    sleep(delay).await;
                    if with_existing(&hash, |e| e.fetch_id) != Some(fetch_id) {
                        return;
                    }
                    continue;
                }
                with_existing(&hash, |e| {
                    e.state.error = Some(error.clone());
                    e.state.error_updated_at = now();
                    e.state.status = if e.state.data.is_some() { Status::Success } else { Status::Error };
                    // TanStack keeps `status: 'error'` even with stale data.
                    e.state.status = Status::Error;
                    e.state.fetch_status = FetchStatus::Idle;
                });
                on_query_error(&key, &meta, &error);
                notify(&hash);
                break;
            }
        }
    }
    let unobserved = with_existing(&hash, |e| e.observers == 0).unwrap_or(false);
    if unobserved {
        schedule_gc(&hash);
    }
}

fn ensure_focus_listener() {
    FOCUS_LISTENER.with(|installed| {
        if *installed.borrow() {
            return;
        }
        *installed.borrow_mut() = true;
        let handler = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(|| {
            let doc = web_sys::window().and_then(|w| w.document());
            if doc.map(|d| d.visibility_state() == web_sys::VisibilityState::Hidden).unwrap_or(false) {
                return;
            }
            let hashes: Vec<String> = CACHE.with(|c| {
                c.borrow()
                    .iter()
                    .filter(|(_, e)| e.enabled_observers > 0 && e.refetch_on_window_focus && e.is_stale(e.stale_time))
                    .map(|(h, _)| h.clone())
                    .collect()
            });
            for h in hashes {
                leptos::task::spawn_local(run_fetch(h));
            }
        });
        let window = web_sys::window().unwrap();
        let _ = window.add_event_listener_with_callback("focus", handler.as_ref().unchecked_ref());
        if let Some(doc) = window.document() {
            let _ = doc.add_event_listener_with_callback("visibilitychange", handler.as_ref().unchecked_ref());
        }
        handler.forget();
    });
}

// ── Options ─────────────────────────────────────────────────────────────────

pub struct QueryOptions<T> {
    pub key: Signal<Value>,
    pub fetcher: Rc<dyn Fn(Value) -> BoxFut<Result<T, ApiError>>>,
    pub enabled: Signal<bool>,
    pub stale_time: f64,
    pub gc_time: f64,
    pub retry: Retry,
    pub retry_delay: Option<Rc<dyn Fn(u32, &ApiError) -> f64>>,
    pub refetch_interval: Option<Signal<Option<f64>>>,
    pub refetch_on_window_focus: bool,
    /// `refetchOnMount`: refetch stale data when an observer mounts.
    pub refetch_on_mount: bool,
    pub meta: Meta,
    /// `placeholderData: keepPreviousData`.
    pub keep_previous_data: bool,
    pub initial_data: Option<Rc<dyn Fn() -> Option<T>>>,
}

impl<T: Clone + Send + Sync + 'static> QueryOptions<T> {
    pub fn new<F, Fut>(key: impl Into<Signal<Value>>, fetcher: F) -> Self
    where
        F: Fn(Value) -> Fut + 'static,
        Fut: Future<Output = Result<T, ApiError>> + 'static,
    {
        Self {
            key: key.into(),
            fetcher: Rc::new(move |k| Box::pin(fetcher(k))),
            enabled: Signal::stored(true),
            stale_time: 0.0,
            gc_time: 5.0 * 60.0 * 1000.0,
            retry: Retry::default(),
            retry_delay: None,
            refetch_interval: None,
            refetch_on_window_focus: true,
            refetch_on_mount: true,
            meta: Meta::default(),
            keep_previous_data: false,
            initial_data: None,
        }
    }

    pub fn enabled(mut self, enabled: impl Into<Signal<bool>>) -> Self {
        self.enabled = enabled.into();
        self
    }
    pub fn stale_time(mut self, ms: f64) -> Self {
        self.stale_time = ms;
        self
    }
    pub fn gc_time(mut self, ms: f64) -> Self {
        self.gc_time = ms;
        self
    }
    pub fn retry(mut self, retry: Retry) -> Self {
        self.retry = retry;
        self
    }
    pub fn retry_fn(mut self, f: impl Fn(u32, &ApiError) -> bool + 'static) -> Self {
        self.retry = Retry::Custom(Rc::new(f));
        self
    }
    pub fn retry_delay(mut self, f: impl Fn(u32, &ApiError) -> f64 + 'static) -> Self {
        self.retry_delay = Some(Rc::new(f));
        self
    }
    pub fn refetch_interval(mut self, ms: impl Into<Signal<Option<f64>>>) -> Self {
        self.refetch_interval = Some(ms.into());
        self
    }
    pub fn refetch_on_window_focus(mut self, v: bool) -> Self {
        self.refetch_on_window_focus = v;
        self
    }
    pub fn refetch_on_mount(mut self, v: bool) -> Self {
        self.refetch_on_mount = v;
        self
    }
    pub fn disable_toast(mut self) -> Self {
        self.meta.disable_toast = true;
        self
    }
    pub fn meta(mut self, meta: Meta) -> Self {
        self.meta = meta;
        self
    }
    pub fn keep_previous_data(mut self) -> Self {
        self.keep_previous_data = true;
        self
    }
    pub fn initial_data(mut self, f: impl Fn() -> Option<T> + 'static) -> Self {
        self.initial_data = Some(Rc::new(f));
        self
    }
}

/// Handle returned by [`use_query`]; cheap to copy into views.
pub struct Query<T> {
    key: Memo<String>,
    key_value: Signal<Value>,
    enabled: Signal<bool>,
    previous: StoredValue<Option<String>, LocalStorage>,
    keep_previous: bool,
    _t: PhantomData<fn() -> T>,
}

impl<T> Clone for Query<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Query<T> {}

impl<T: Clone + Send + Sync + 'static> Query<T> {
    fn state(&self) -> QueryState {
        let hash = self.key.get();
        let key = self.key_value.get_untracked();
        with_entry(&hash, &key, |e| {
            e.trigger.track();
            e.state.clone()
        })
    }

    fn downcast(data: &AnyData) -> Option<T> {
        data.downcast_ref::<T>().cloned()
    }

    /// `data` (with `keepPreviousData` placeholder support).
    pub fn data(&self) -> Option<T> {
        let state = self.state();
        if let Some(d) = state.data.as_ref() {
            return Self::downcast(d);
        }
        if self.keep_previous {
            if let Some(prev) = self.previous.get_value() {
                return CACHE.with(|c| {
                    let c = c.borrow();
                    let e = c.get(&prev)?;
                    e.trigger.track();
                    e.state.data.as_ref().and_then(Self::downcast)
                });
            }
        }
        None
    }

    pub fn data_untracked(&self) -> Option<T> {
        untrack(|| self.data())
    }

    pub fn error(&self) -> Option<ApiError> {
        self.state().error
    }
    pub fn status(&self) -> Status {
        self.state().status
    }
    pub fn is_pending(&self) -> bool {
        self.state().status == Status::Pending
    }
    pub fn is_success(&self) -> bool {
        self.state().status == Status::Success
    }
    pub fn is_error(&self) -> bool {
        self.state().status == Status::Error
    }
    pub fn is_fetching(&self) -> bool {
        self.state().fetch_status == FetchStatus::Fetching
    }
    /// `isLoading` = pending && fetching.
    pub fn is_loading(&self) -> bool {
        let s = self.state();
        s.status == Status::Pending && s.fetch_status == FetchStatus::Fetching
    }
    pub fn is_fetched(&self) -> bool {
        let s = self.state();
        s.data_updated_at > 0.0 || s.error_updated_at > 0.0
    }
    pub fn is_placeholder_data(&self) -> bool {
        let s = self.state();
        s.data.is_none() && self.keep_previous && self.data().is_some()
    }
    pub fn is_refetch_error(&self) -> bool {
        let s = self.state();
        s.status == Status::Error && s.data.is_some()
    }
    pub fn failure_count(&self) -> u32 {
        self.state().failure_count
    }
    pub fn data_updated_at(&self) -> f64 {
        self.state().data_updated_at
    }
    pub fn enabled(&self) -> bool {
        self.enabled.get()
    }
    pub fn key(&self) -> Value {
        self.key_value.get()
    }

    /// `refetch()`.
    pub fn refetch(&self) {
        let hash = self.key.get_untracked();
        leptos::task::spawn_local(run_fetch(hash));
    }

    pub async fn refetch_async(&self) {
        let hash = self.key.get_untracked();
        run_fetch(hash).await;
    }
}

/// `useQuery(options)`.
pub fn use_query<T: Clone + Send + Sync + 'static>(opts: QueryOptions<T>) -> Query<T> {
    ensure_focus_listener();
    let key_value = opts.key;
    let key = Memo::new(move |_| hash_key(&key_value.get()));
    let enabled = opts.enabled;
    let previous: StoredValue<Option<String>, LocalStorage> = StoredValue::new_local(None);
    let fetcher_src = opts.fetcher.clone();
    let QueryOptions {
        stale_time,
        gc_time,
        retry,
        retry_delay,
        refetch_on_window_focus,
        refetch_on_mount,
        meta,
        initial_data,
        refetch_interval,
        keep_previous_data,
        ..
    } = opts;

    let register = Rc::new(move |hash: &str, key_v: &Value, is_enabled: bool| {
        let fetch_src = fetcher_src.clone();
        let key_for_fetch = key_v.clone();
        let fetcher: Fetcher = Rc::new(move || {
            let fut = fetch_src(key_for_fetch.clone());
            Box::pin(async move { fut.await.map(|d| Arc::new(d) as AnyData) })
        });
        with_entry(hash, key_v, |e| {
            e.fetcher = Some(fetcher);
            e.retry = retry.clone();
            e.retry_delay = retry_delay.clone();
            e.meta = meta.clone();
            e.gc_time = gc_time;
            e.stale_time = stale_time;
            e.refetch_on_window_focus = refetch_on_window_focus;
            e.observers += 1;
            if is_enabled {
                e.enabled_observers += 1;
            }
            if let Some(t) = e.gc_timer.take() {
                web_sys::window().unwrap().clear_timeout_with_handle(t);
            }
            if e.state.data.is_none() && e.state.data_updated_at == 0.0 {
                if let Some(init) = &initial_data {
                    if let Some(d) = init() {
                        e.state.data = Some(Arc::new(d));
                        e.state.status = Status::Success;
                        e.state.data_updated_at = now();
                    }
                }
            }
            is_enabled && (e.state.data.is_none() && e.state.error.is_none() || (refetch_on_mount && e.is_stale(stale_time)) || e.state.is_invalidated)
        })
    });

    // Subscribe/unsubscribe as the key or `enabled` change.
    let register_effect = register.clone();
    Effect::new(move |prev: Option<(String, bool)>| {
        let hash = key.get();
        let is_enabled = enabled.get();
        let key_v = key_value.get_untracked();
        if let Some((prev_hash, prev_enabled)) = &prev {
            with_existing(prev_hash, |e| {
                e.observers = e.observers.saturating_sub(1);
                if *prev_enabled {
                    e.enabled_observers = e.enabled_observers.saturating_sub(1);
                }
            });
            schedule_gc(prev_hash);
            if prev_hash != &hash && keep_previous_data {
                previous.set_value(Some(prev_hash.clone()));
            }
        }
        let should_fetch = register_effect(&hash, &key_v, is_enabled);
        notify(&hash);
        if should_fetch {
            leptos::task::spawn_local(run_fetch(hash.clone()));
        }
        (hash, is_enabled)
    });

    // Unsubscribe on unmount.
    let cleanup_key = key;
    let cleanup_enabled = enabled;
    on_cleanup(move || {
        let hash = cleanup_key.get_untracked();
        let was_enabled = cleanup_enabled.get_untracked();
        with_existing(&hash, |e| {
            e.observers = e.observers.saturating_sub(1);
            if was_enabled {
                e.enabled_observers = e.enabled_observers.saturating_sub(1);
            }
        });
        schedule_gc(&hash);
    });

    // refetchInterval
    if let Some(interval) = refetch_interval {
        Effect::new(move |_| {
            let hash = key.get();
            let is_enabled = enabled.get();
            let Some(ms) = interval.get().filter(|ms| *ms > 0.0) else {
                return;
            };
            if !is_enabled {
                return;
            }
            let cb = wasm_bindgen::closure::Closure::<dyn FnMut()>::new(move || {
                leptos::task::spawn_local(run_fetch(hash.clone()));
            });
            let window = web_sys::window().unwrap();
            let handle = window
                .set_interval_with_callback_and_timeout_and_arguments_0(cb.as_ref().unchecked_ref(), ms as i32)
                .unwrap_or(0);
            let cb = send_wrapper::SendWrapper::new(cb);
            on_cleanup(move || {
                web_sys::window().unwrap().clear_interval_with_handle(handle);
                drop(cb);
            });
        });
    }

    Query {
        key,
        key_value,
        enabled,
        previous,
        keep_previous: keep_previous_data,
        _t: PhantomData,
    }
}

// ── QueryClient ─────────────────────────────────────────────────────────────

fn matching_hashes(prefix: &Value) -> Vec<String> {
    CACHE.with(|c| {
        c.borrow()
            .iter()
            .filter(|(_, e)| key_matches(&e.key, prefix))
            .map(|(h, _)| h.clone())
            .collect()
    })
}

/// `queryClient.invalidateQueries({ queryKey })`: mark stale, refetch active.
pub fn invalidate_queries(prefix: &Value) {
    for hash in matching_hashes(prefix) {
        let active = with_existing(&hash, |e| {
            e.state.is_invalidated = true;
            e.enabled_observers > 0
        })
        .unwrap_or(false);
        notify(&hash);
        if active {
            leptos::task::spawn_local(async move {
                // Cancel any in-flight fetch so the refetch reflects new state.
                with_existing(&hash, |e| {
                    if e.state.fetch_status == FetchStatus::Fetching {
                        e.fetch_id += 1;
                        e.state.fetch_status = FetchStatus::Idle;
                    }
                });
                run_fetch(hash).await;
            });
        }
    }
}

/// Awaitable variant (`await queryClient.invalidateQueries(...)`).
pub async fn invalidate_queries_async(prefix: &Value) {
    let mut active = Vec::new();
    for hash in matching_hashes(prefix) {
        let is_active = with_existing(&hash, |e| {
            e.state.is_invalidated = true;
            if e.enabled_observers > 0 && e.state.fetch_status == FetchStatus::Fetching {
                e.fetch_id += 1;
                e.state.fetch_status = FetchStatus::Idle;
            }
            e.enabled_observers > 0
        })
        .unwrap_or(false);
        notify(&hash);
        if is_active {
            active.push(hash);
        }
    }
    futures::future::join_all(active.into_iter().map(run_fetch)).await;
}

/// `queryClient.refetchQueries({ queryKey })`.
pub fn refetch_queries(prefix: &Value) {
    for hash in matching_hashes(prefix) {
        if with_existing(&hash, |e| e.enabled_observers > 0).unwrap_or(false) {
            leptos::task::spawn_local(run_fetch(hash));
        }
    }
}

/// `queryClient.removeQueries({ queryKey })`.
pub fn remove_queries(prefix: &Value) {
    for hash in matching_hashes(prefix) {
        let trigger = CACHE.with(|c| c.borrow_mut().remove(&hash).map(|e| e.trigger));
        if let Some(t) = trigger {
            t.notify();
        }
    }
}

/// `queryClient.cancelQueries({ queryKey })`.
pub fn cancel_queries(prefix: &Value) {
    for hash in matching_hashes(prefix) {
        with_existing(&hash, |e| {
            if e.state.fetch_status == FetchStatus::Fetching {
                e.fetch_id += 1;
                e.state.fetch_status = FetchStatus::Idle;
            }
        });
        notify(&hash);
    }
}

pub fn get_query_data<T: Clone + Send + Sync + 'static>(key: &Value) -> Option<T> {
    let hash = hash_key(key);
    CACHE.with(|c| {
        c.borrow()
            .get(&hash)?
            .state
            .data
            .as_ref()?
            .downcast_ref::<T>()
            .cloned()
    })
}

/// `queryClient.setQueryData(key, updater)`.
pub fn set_query_data<T: Clone + Send + Sync + 'static>(key: &Value, updater: impl FnOnce(Option<T>) -> Option<T>) {
    let hash = hash_key(key);
    let current = get_query_data::<T>(key);
    let Some(next) = updater(current) else {
        return;
    };
    with_entry(&hash, key, |e| {
        e.state.data = Some(Arc::new(next));
        e.state.data_updated_at = now();
        e.state.status = Status::Success;
        e.state.error = None;
        e.state.is_invalidated = false;
    });
    notify(&hash);
    if with_existing(&hash, |e| e.observers == 0).unwrap_or(false) {
        schedule_gc(&hash);
    }
}

/// `queryClient.setQueriesData({ queryKey }, updater)`.
pub fn set_queries_data<T: Clone + Send + Sync + 'static>(prefix: &Value, updater: impl Fn(Option<T>) -> Option<T>) {
    for hash in matching_hashes(prefix) {
        let key = with_existing(&hash, |e| e.key.clone()).unwrap();
        set_query_data::<T>(&key, &updater);
    }
}

/// Keys currently cached under `prefix` (`queryCache.findAll`).
pub fn find_all_keys(prefix: &Value) -> Vec<Value> {
    CACHE.with(|c| {
        c.borrow()
            .values()
            .filter(|e| key_matches(&e.key, prefix))
            .map(|e| e.key.clone())
            .collect()
    })
}

/// `queryClient.fetchQuery({ queryKey, queryFn, staleTime })`.
pub async fn fetch_query<T, F, Fut>(key: Value, stale_time: f64, fetcher: F) -> Result<T, ApiError>
where
    T: Clone + Send + Sync + 'static,
    F: Fn() -> Fut + 'static,
    Fut: Future<Output = Result<T, ApiError>> + 'static,
{
    let hash = hash_key(&key);
    let fresh = CACHE.with(|c| {
        c.borrow()
            .get(&hash)
            .filter(|e| !e.is_stale(stale_time))
            .and_then(|e| e.state.data.as_ref()?.downcast_ref::<T>().cloned())
    });
    if let Some(d) = fresh {
        return Ok(d);
    }
    let result = fetcher().await;
    if let Ok(d) = &result {
        let d = d.clone();
        set_query_data::<T>(&key, move |_| Some(d));
    }
    result
}

/// `queryClient.ensureQueryData(...)` — cached data regardless of staleness.
pub async fn ensure_query_data<T, F, Fut>(key: Value, fetcher: F) -> Result<T, ApiError>
where
    T: Clone + Send + Sync + 'static,
    F: Fn() -> Fut + 'static,
    Fut: Future<Output = Result<T, ApiError>> + 'static,
{
    if let Some(d) = get_query_data::<T>(&key) {
        return Ok(d);
    }
    fetch_query(key, f64::INFINITY, fetcher).await
}

/// Convenience for building JSON keys: `qk!["settings", backend_id]`.
#[macro_export]
macro_rules! qk {
    ($($e:expr),* $(,)?) => { serde_json::json!([$($e),*]) };
}
