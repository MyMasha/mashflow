//! Port of `components/shared/loading-spinner.tsx`.

use leptos::prelude::*;

use crate::cn;
use crate::icons::LOADING_OUTER;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpinnerSize {
    Small,
    Large,
}

#[component]
pub fn LoadingSpinner(
    size: SpinnerSize,
    #[prop(optional, into)] class: String,
    #[prop(optional, into)] outer_class: String,
) -> impl IntoView {
    let size_style = match size {
        SpinnerSize::Small => "w-6.25 h-6.25",
        SpinnerSize::Large => "w-12.5 h-12.5",
    };
    view! {
        <div data-testid="loading-spinner" class=cn!("relative", size_style, class)>
            {LOADING_OUTER.view(cn!("absolute animate-spin", size_style, outer_class))}
        </div>
    }
}
