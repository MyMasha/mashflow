//! zustand `persist` middleware equivalent: state is stored under `name` as
//! `{"state": {...}, "version": N}` and shallow-merged over the initial state.

use leptos::prelude::*;
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

use crate::utils::storage;

pub struct Persisted<T: 'static> {
    pub name: &'static str,
    pub version: u32,
    pub signal: ArcRwSignal<T>,
}

impl<T> Persisted<T>
where
    T: Clone + Default + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    pub fn load(name: &'static str, version: u32) -> Self {
        let initial = T::default();
        let merged = match storage::local_get_json(name).and_then(|v| v.get("state").cloned()) {
            Some(Value::Object(stored)) => {
                let mut base = serde_json::to_value(&initial).unwrap_or(Value::Null);
                if let Some(obj) = base.as_object_mut() {
                    for (k, v) in stored {
                        obj.insert(k, v);
                    }
                }
                serde_json::from_value(base).unwrap_or(initial)
            }
            _ => initial,
        };
        Self {
            name,
            version,
            signal: ArcRwSignal::new(merged),
        }
    }

    fn persist(&self, state: &T) {
        if let Ok(v) = serde_json::to_value(state) {
            storage::local_set_json(self.name, &serde_json::json!({ "state": v, "version": self.version }));
        }
    }

    /// Reactive read.
    pub fn get(&self) -> T {
        self.signal.get()
    }

    pub fn with<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        self.signal.with(f)
    }

    pub fn get_untracked(&self) -> T {
        self.signal.get_untracked()
    }

    /// `set(updater)` + persist.
    pub fn update(&self, f: impl FnOnce(&mut T)) {
        let mut next = self.signal.get_untracked();
        f(&mut next);
        self.persist(&next);
        self.signal.set(next);
    }
}
