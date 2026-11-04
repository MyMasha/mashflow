//! Port of `src/routes/not-found.tsx`.

use leptos::prelude::*;

use crate::components::shared::navigation_link::NavigationLink;
use crate::i18n::t;
use crate::icons::{SvgProps, EXCLAMATION_CIRCLE, LUCIDE_ARROW_LEFT};
use crate::utils::classes::form_control_back_nav_button;
use crate::cn;

#[component]
pub fn NotFound() -> impl IntoView {
    view! {
        <div
            data-testid="not-found-screen"
            class="flex h-full flex-col items-center justify-center px-6 py-20 text-center"
        >
            {EXCLAMATION_CIRCLE.view_with(SvgProps {
                class: "size-12 text-muted".into(),
                attrs: vec![("aria-hidden".into(), "true".into())],
                ..Default::default()
            })}
            <h1 class="mt-4 text-sm font-medium text-content">{move || t("NOT_FOUND$TITLE")}</h1>
            <p class="mt-2 text-sm text-muted">{move || t("NOT_FOUND$MESSAGE")}</p>
            <NavigationLink
                to="/"
                test_id="not-found-home-link"
                class=Signal::derive(move || {
                    cn!(form_control_back_nav_button(), "mt-6 self-center")
                })
            >
                {LUCIDE_ARROW_LEFT.view_with(SvgProps {
                    size: Some("20".into()),
                    attrs: vec![("aria-hidden".into(), "true".into())],
                    ..Default::default()
                })}
                {move || t("BUTTON$HOME")}
            </NavigationLink>
        </div>
    }
}
