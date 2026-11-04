//! Port of `src/stores/free-models-store.ts`.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use leptos::prelude::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FreeModelsState {
    pub free_models: BTreeSet<String>,
    pub default_model: Option<String>,
    pub default_model_ready: bool,
}

pub fn store() -> &'static ArcRwSignal<FreeModelsState> {
    static S: OnceLock<ArcRwSignal<FreeModelsState>> = OnceLock::new();
    S.get_or_init(|| ArcRwSignal::new(FreeModelsState::default()))
}

/// `useFreeModels()` (reactive).
pub fn free_models() -> BTreeSet<String> {
    store().with(|s| s.free_models.clone())
}

pub fn default_model() -> Option<String> {
    store().with(|s| s.default_model.clone())
}

pub fn default_model_ready() -> bool {
    store().with(|s| s.default_model_ready)
}

pub fn set_flags(free_models: BTreeSet<String>, default_model: Option<String>) {
    store().set(FreeModelsState {
        free_models,
        default_model,
        default_model_ready: true,
    });
}

pub fn mark_default_model_ready() {
    store().update(|s| s.default_model_ready = true);
}

pub fn reset_flags() {
    store().set(FreeModelsState::default());
}
