//! `useInfiniteQuery` built on the keyed cache: data is `{ pages, pageParams }`
//! and a refetch re-requests every loaded page in sequence (TanStack v5).

use std::future::Future;
use std::rc::Rc;

use leptos::prelude::*;
use serde_json::Value;

use super::{get_query_data, set_query_data, use_query, BoxFut, Meta, Query, QueryOptions, Retry};
use crate::api::error::ApiError;

#[derive(Clone, Debug, PartialEq)]
pub struct Page<P> {
    pub pages: Vec<P>,
    pub page_params: Vec<Value>,
}

impl<P> Default for Page<P> {
    fn default() -> Self {
        Self {
            pages: Vec::new(),
            page_params: Vec::new(),
        }
    }
}

pub struct InfiniteQueryOptions<P> {
    pub key: Signal<Value>,
    pub fetch_page: Rc<dyn Fn(Value, Value) -> BoxFut<Result<P, ApiError>>>,
    pub initial_page_param: Value,
    pub get_next_page_param: Rc<dyn Fn(&P, &[P]) -> Option<Value>>,
    pub enabled: Signal<bool>,
    pub stale_time: f64,
    pub refetch_interval: Option<Signal<Option<f64>>>,
    pub meta: Meta,
    pub retry: Retry,
}

impl<P: Clone + Send + Sync + 'static> InfiniteQueryOptions<P> {
    /// `fetch_page(key, page_param)`.
    pub fn new<F, Fut, G>(key: impl Into<Signal<Value>>, initial_page_param: Value, fetch_page: F, next: G) -> Self
    where
        F: Fn(Value, Value) -> Fut + 'static,
        Fut: Future<Output = Result<P, ApiError>> + 'static,
        G: Fn(&P, &[P]) -> Option<Value> + 'static,
    {
        Self {
            key: key.into(),
            fetch_page: Rc::new(move |k, p| Box::pin(fetch_page(k, p))),
            initial_page_param,
            get_next_page_param: Rc::new(next),
            enabled: Signal::stored(true),
            stale_time: 0.0,
            refetch_interval: None,
            meta: Meta::default(),
            retry: Retry::default(),
        }
    }
    pub fn enabled(mut self, e: impl Into<Signal<bool>>) -> Self {
        self.enabled = e.into();
        self
    }
    pub fn stale_time(mut self, ms: f64) -> Self {
        self.stale_time = ms;
        self
    }
    pub fn refetch_interval(mut self, ms: impl Into<Signal<Option<f64>>>) -> Self {
        self.refetch_interval = Some(ms.into());
        self
    }
    pub fn meta(mut self, meta: Meta) -> Self {
        self.meta = meta;
        self
    }
    pub fn retry(mut self, retry: Retry) -> Self {
        self.retry = retry;
        self
    }
}

pub struct InfiniteQuery<P> {
    pub query: Query<Page<P>>,
    fetch_page: StoredValue<Rc<dyn Fn(Value, Value) -> BoxFut<Result<P, ApiError>>>, LocalStorage>,
    next: StoredValue<Rc<dyn Fn(&P, &[P]) -> Option<Value>>, LocalStorage>,
    fetching_next: RwSignal<bool>,
}

impl<P> Clone for InfiniteQuery<P> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<P> Copy for InfiniteQuery<P> {}

impl<P: Clone + Send + Sync + 'static> InfiniteQuery<P> {
    pub fn data(&self) -> Option<Page<P>> {
        self.query.data()
    }
    pub fn pages(&self) -> Vec<P> {
        self.query.data().map(|d| d.pages).unwrap_or_default()
    }
    pub fn is_loading(&self) -> bool {
        self.query.is_loading()
    }
    pub fn is_pending(&self) -> bool {
        self.query.is_pending()
    }
    pub fn is_fetching(&self) -> bool {
        self.query.is_fetching() || self.fetching_next.get()
    }
    pub fn is_error(&self) -> bool {
        self.query.is_error()
    }
    pub fn error(&self) -> Option<ApiError> {
        self.query.error()
    }
    pub fn is_fetching_next_page(&self) -> bool {
        self.fetching_next.get()
    }
    pub fn has_next_page(&self) -> bool {
        let next = self.next.get_value();
        self.query
            .data()
            .and_then(|d| d.pages.last().cloned().map(|last| next(&last, &d.pages)))
            .flatten()
            .is_some()
    }
    pub fn refetch(&self) {
        self.query.refetch();
    }

    pub fn fetch_next_page(&self) {
        let this = *self;
        if this.fetching_next.get_untracked() {
            return;
        }
        leptos::task::spawn_local(async move {
            let key = this.query.key_value_untracked();
            let Some(current) = get_query_data::<Page<P>>(&key) else { return };
            let Some(last) = current.pages.last() else { return };
            let next = this.next.get_value();
            let Some(param) = next(last, &current.pages) else { return };
            this.fetching_next.set(true);
            let fetch = this.fetch_page.get_value();
            let result = fetch(key.clone(), param.clone()).await;
            let _ = this.fetching_next.try_set(false);
            if let Ok(page) = result {
                set_query_data::<Page<P>>(&key, move |old| {
                    let mut d = old.unwrap_or_default();
                    d.pages.push(page);
                    d.page_params.push(param);
                    Some(d)
                });
            }
        });
    }
}

impl<T: Clone + Send + Sync + 'static> Query<T> {
    pub(crate) fn key_value_untracked(&self) -> Value {
        self.key_value.get_untracked()
    }
}

pub fn use_infinite_query<P: Clone + Send + Sync + 'static>(opts: InfiniteQueryOptions<P>) -> InfiniteQuery<P> {
    let fetch_page = opts.fetch_page.clone();
    let next = opts.get_next_page_param.clone();
    let initial = opts.initial_page_param.clone();
    let fp = fetch_page.clone();
    let nx = next.clone();
    let fetcher = move |key: Value| {
        let fp = fp.clone();
        let nx = nx.clone();
        let initial = initial.clone();
        async move {
            // Refetch as many pages as are currently loaded (at least one).
            let existing = get_query_data::<Page<P>>(&key);
            let count = existing.as_ref().map_or(1, |d| d.pages.len().max(1));
            let mut data = Page::<P>::default();
            let mut param = initial;
            for _ in 0..count {
                let page = fp(key.clone(), param.clone()).await?;
                data.pages.push(page);
                data.page_params.push(param.clone());
                match nx(data.pages.last().unwrap(), &data.pages) {
                    Some(p) => param = p,
                    None => break,
                }
            }
            Ok(data)
        }
    };
    let mut qo = QueryOptions::new(opts.key, fetcher)
        .enabled(opts.enabled)
        .stale_time(opts.stale_time)
        .meta(opts.meta)
        .retry(opts.retry);
    if let Some(i) = opts.refetch_interval {
        qo = qo.refetch_interval(i);
    }
    let query = use_query(qo);
    InfiniteQuery {
        query,
        fetch_page: StoredValue::new_local(fetch_page),
        next: StoredValue::new_local(next),
        fetching_next: RwSignal::new(false),
    }
}
