//! Port of `src/routes/home.tsx`.

use leptos::prelude::*;

use crate::components::features::home::home_chat_launcher::HomeChatLauncher;

#[component]
pub fn HomeScreen() -> impl IntoView {
    view! {
        <div
            data-testid="home-screen"
            class="custom-scrollbar-always h-full overflow-y-auto rounded-xl bg-transparent px-4 md:px-0 lg:px-10.5"
        >
            <div class="md:px-4 lg:px-0"></div>
            <HomeChatLauncher />
        </div>
    }
}
