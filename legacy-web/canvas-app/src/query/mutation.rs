//! `useMutation` / `useIsMutating` and the global `MutationCache.onError`.

use std::cell::RefCell;
use std::future::Future;
use std::rc::Rc;
use std::sync::OnceLock;

use leptos::prelude::*;
use serde_json::Value;

use super::{key_matches, BoxFut};
use crate::api::error::ApiError;

type MutateFn<V, T> = Rc<dyn Fn(V) -> BoxFut<Result<T, ApiError>>>;

pub struct MutationOptions<V, T> {
    pub mutation_fn: MutateFn<V, T>,
    pub mutation_key: Option<Value>,
    pub on_mutate: Option<Rc<dyn Fn(&V)>>,
    pub on_success: Option<Rc<dyn Fn(&T, &V)>>,
    pub on_error: Option<Rc<dyn Fn(&ApiError, &V)>>,
    pub on_settled: Option<Rc<dyn Fn(Option<&T>, Option<&ApiError>, &V)>>,
    pub disable_toast: bool,
}

impl<V: 'static, T: 'static> MutationOptions<V, T> {
    pub fn new<F, Fut>(f: F) -> Self
    where
        F: Fn(V) -> Fut + 'static,
        Fut: Future<Output = Result<T, ApiError>> + 'static,
    {
        Self {
            mutation_fn: Rc::new(move |v| Box::pin(f(v))),
            mutation_key: None,
            on_mutate: None,
            on_success: None,
            on_error: None,
            on_settled: None,
            disable_toast: false,
        }
    }
    pub fn key(mut self, key: Value) -> Self {
        self.mutation_key = Some(key);
        self
    }
    pub fn on_mutate(mut self, f: impl Fn(&V) + 'static) -> Self {
        self.on_mutate = Some(Rc::new(f));
        self
    }
    pub fn on_success(mut self, f: impl Fn(&T, &V) + 'static) -> Self {
        self.on_success = Some(Rc::new(f));
        self
    }
    pub fn on_error(mut self, f: impl Fn(&ApiError, &V) + 'static) -> Self {
        self.on_error = Some(Rc::new(f));
        self
    }
    pub fn on_settled(mut self, f: impl Fn(Option<&T>, Option<&ApiError>, &V) + 'static) -> Self {
        self.on_settled = Some(Rc::new(f));
        self
    }
    pub fn disable_toast(mut self) -> Self {
        self.disable_toast = true;
        self
    }
}

thread_local! {
    static OPTIONS: RefCell<Vec<Option<Rc<dyn std::any::Any>>>> = const { RefCell::new(Vec::new()) };
}

/// Pending mutation keys (for `useIsMutating`).
fn pending_keys() -> &'static ArcRwSignal<Vec<(u64, Option<Value>)>> {
    static PENDING: OnceLock<ArcRwSignal<Vec<(u64, Option<Value>)>>> = OnceLock::new();
    PENDING.get_or_init(|| ArcRwSignal::new(Vec::new()))
}

fn next_id() -> u64 {
    thread_local! { static ID: RefCell<u64> = const { RefCell::new(0) }; }
    ID.with(|id| {
        *id.borrow_mut() += 1;
        *id.borrow()
    })
}

/// `useIsMutating({ mutationKey })`.
pub fn use_is_mutating(prefix: Option<Value>) -> usize {
    pending_keys().with(|p| {
        p.iter()
            .filter(|(_, k)| match (&prefix, k) {
                (None, _) => true,
                (Some(pre), Some(k)) => key_matches(k, pre),
                (Some(_), None) => false,
            })
            .count()
    })
}

#[derive(Clone, Debug, PartialEq)]
pub enum MutationStatus {
    Idle,
    Pending,
    Success,
    Error,
}

/// Handle returned by [`use_mutation`].
pub struct Mutation<V, T> {
    options: StoredValue<Rc<MutationOptions<V, T>>, LocalStorage>,
    status: RwSignal<MutationStatus>,
    error: RwSignal<Option<ApiError>>,
    data: RwSignal<Option<T>, LocalStorage>,
    variables: RwSignal<Option<V>, LocalStorage>,
}

impl<V, T> Clone for Mutation<V, T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<V, T> Copy for Mutation<V, T> {}

impl<V: Clone + 'static, T: Clone + 'static> Mutation<V, T> {
    pub fn is_pending(&self) -> bool {
        self.status.get() == MutationStatus::Pending
    }
    pub fn is_success(&self) -> bool {
        self.status.get() == MutationStatus::Success
    }
    pub fn is_error(&self) -> bool {
        self.status.get() == MutationStatus::Error
    }
    pub fn is_idle(&self) -> bool {
        self.status.get() == MutationStatus::Idle
    }
    pub fn error(&self) -> Option<ApiError> {
        self.error.get()
    }
    pub fn data(&self) -> Option<T> {
        self.data.get()
    }
    pub fn variables(&self) -> Option<V> {
        self.variables.get()
    }
    pub fn reset(&self) {
        self.status.set(MutationStatus::Idle);
        self.error.set(None);
        self.data.set(None);
        self.variables.set(None);
    }

    /// `mutateAsync(vars)`.
    pub async fn mutate_async(&self, vars: V) -> Result<T, ApiError> {
        self.run(vars, None, None).await
    }

    /// `mutate(vars)`.
    pub fn mutate(&self, vars: V) {
        let this = *self;
        leptos::task::spawn_local(async move {
            let _ = this.run(vars, None, None).await;
        });
    }

    /// `mutate(vars, { onSuccess, onError })`.
    pub fn mutate_with(
        &self,
        vars: V,
        on_success: impl Fn(&T) + 'static,
        on_error: impl Fn(&ApiError) + 'static,
    ) {
        let this = *self;
        let s: Rc<dyn Fn(&T)> = Rc::new(on_success);
        let e: Rc<dyn Fn(&ApiError)> = Rc::new(on_error);
        leptos::task::spawn_local(async move {
            let _ = this.run(vars, Some(s), Some(e)).await;
        });
    }

    async fn run(
        &self,
        vars: V,
        local_success: Option<Rc<dyn Fn(&T)>>,
        local_error: Option<Rc<dyn Fn(&ApiError)>>,
    ) -> Result<T, ApiError> {
        let opts = self.options.get_value();
        let id = next_id();
        pending_keys().update(|p| p.push((id, opts.mutation_key.clone())));
        self.status.set(MutationStatus::Pending);
        self.error.set(None);
        self.variables.set(Some(vars.clone()));
        if let Some(f) = &opts.on_mutate {
            f(&vars);
        }
        let result = (opts.mutation_fn)(vars.clone()).await;
        pending_keys().update(|p| p.retain(|(i, _)| *i != id));
        match &result {
            Ok(data) => {
                // Writes are ignored when the owning component has unmounted.
                let _ = self.data.try_set(Some(data.clone()));
                let _ = self.status.try_set(MutationStatus::Success);
                if let Some(f) = &opts.on_success {
                    f(data, &vars);
                }
                if let Some(f) = &opts.on_settled {
                    f(Some(data), None, &vars);
                }
                if let Some(f) = local_success {
                    f(data);
                }
            }
            Err(err) => {
                let _ = self.error.try_set(Some(err.clone()));
                let _ = self.status.try_set(MutationStatus::Error);
                on_mutation_error(err, opts.disable_toast);
                if let Some(f) = &opts.on_error {
                    f(err, &vars);
                }
                if let Some(f) = &opts.on_settled {
                    f(None, Some(err), &vars);
                }
                if let Some(f) = local_error {
                    f(err);
                }
            }
        }
        result
    }
}

/// Global `MutationCache.onError`.
fn on_mutation_error(error: &ApiError, disable_toast: bool) {
    if error.status() == Some(401) {
        super::invalidate_queries(&serde_json::json!(["user", "authenticated"]));
    }
    if !disable_toast && !super::is_active_cloud_backend_auth_error(error) {
        let message = crate::utils::api_error_message::retrieve_axios_error_message(error);
        let message = if message.is_empty() {
            crate::i18n::t_untracked("ERROR$GENERIC")
        } else {
            message
        };
        crate::components::toast::display_error_toast(Some(&message));
    }
}

/// `useMutation(options)`.
pub fn use_mutation<V: Clone + 'static, T: Clone + 'static>(options: MutationOptions<V, T>) -> Mutation<V, T> {
    Mutation {
        options: StoredValue::new_local(Rc::new(options)),
        status: RwSignal::new(MutationStatus::Idle),
        error: RwSignal::new(None),
        data: RwSignal::new_local(None),
        variables: RwSignal::new_local(None),
    }
}
