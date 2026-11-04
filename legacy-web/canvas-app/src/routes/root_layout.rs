//! Port of `src/routes/root-layout.tsx` (web shell; desktop-only chrome and
//! the lazy overlays land with their own milestones).

use leptos::prelude::*;
use leptos_router::components::Outlet;

use crate::components::features::sidebar::sidebar::Sidebar;
use crate::components::features::sidebar::sidebar_mobile_menu_bar::SidebarMobileMenuBar;
use crate::components::features::sidebar::sidebar_mobile_nav::SidebarMobileNavProvider;
use crate::hooks::settings::use_settings;
use crate::i18n;

#[component]
pub fn RootLayout() -> impl IntoView {
    let settings = use_settings();

    // `i18n.changeLanguage(settings.language)` effect. A null persisted
    // preference must not override browser detection.
    Effect::new(move |_| {
        if let Some(settings) = settings.data() {
            if let Some(language) = settings.language_preference().map(str::to_string) {
                if language != i18n::language() {
                    i18n::change_language(&language);
                }
            }
        }
    });

    view! {
        <SidebarMobileNavProvider>
            <div
                data-testid="root-layout"
                class="h-screen lg:min-w-5xl flex flex-col md:flex-row bg-base overflow-hidden p-0"
            >
                <Sidebar />
                <div class="flex min-h-0 flex-col w-full min-w-0 h-full gap-3">
                    <SidebarMobileMenuBar />
                    <div id="root-outlet" class="relative flex-1 overflow-auto px-0 custom-scrollbar">
                        <Outlet />
                    </div>
                </div>
            </div>
        </SidebarMobileNavProvider>
    }
}

