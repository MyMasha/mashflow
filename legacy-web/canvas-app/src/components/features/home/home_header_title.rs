//! Port of `components/features/home/home-header/home-header-title.tsx`.

use leptos::prelude::*;

use crate::i18n::t;

#[component]
pub fn HomeHeaderTitle() -> impl IntoView {
    view! {
        <div class="flex w-full flex-col items-center gap-2 py-2">
            <h1 class="w-full text-center leading-normal text-[32px] text-contrast font-medium">
                {move || t("HOME$WHAT_TO_WORK_ON")}
            </h1>
            <p
                data-testid="home-header-subtitle"
                class="text-center text-[var(--oh-text-tertiary)]"
            >
                {move || t("HOME$ENGINEERING_TASKS_SUBHEADER")}
            </p>
        </div>
    }
}
