//! Port of `src/root.tsx` gates + `src/routes.ts` for the web build.

use leptos::prelude::*;
use leptos_router::components::{ParentRoute, Route, Router, Routes};
use leptos_router::path;

use crate::api::agent_server_compatibility::{
    is_agent_server_auth_error, is_agent_server_unavailable_error,
};
use crate::api::backend_registry::active_store::{is_no_backend, use_active_backend};
use crate::components::shared::loading_spinner::{LoadingSpinner, SpinnerSize};
use crate::components::toast::Toaster;
use crate::hooks::config::use_config;
use crate::i18n::t;
use crate::routes::conversation::ConversationScreen;
use crate::routes::home::HomeScreen;
use crate::routes::not_found::NotFound;
use crate::routes::root_layout::RootLayout;

fn full_screen_spinner() -> impl IntoView {
    view! {
        <div class="min-h-screen flex items-center justify-center bg-base">
            <LoadingSpinner size=SpinnerSize::Large />
        </div>
    }
}

fn unavailable_screen(message: String) -> impl IntoView {
    view! {
        <main
            data-testid="agent-server-onboarding-screen"
            class="min-h-screen bg-base px-6 py-10 text-contrast"
        >
            <div class="mx-auto flex min-h-screen max-w-6xl items-center justify-center">
                <div class="rounded-3xl border border-contrast/10 bg-base/80 px-8 py-10 text-center shadow-2xl">
                    <p class="text-sm font-medium">{message}</p>
                </div>
            </div>
        </main>
    }
}

#[component]
pub fn App() -> impl IntoView {
    let active = use_active_backend();
    let no_backend = is_no_backend(&active.backend);
    let config = use_config(Signal::derive(move || {
        !is_no_backend(&use_active_backend().backend)
    }));

    let body = move || {
        if no_backend {
            return unavailable_screen(t("ERROR$GENERIC")).into_any();
        }
        let config_now = config.data();
        if config.is_pending() || config.is_loading() {
            return full_screen_spinner().into_any();
        }
        if let Some(error) = config.error() {
            if is_agent_server_unavailable_error(&error) || is_agent_server_auth_error(&error) {
                return unavailable_screen(error.message().to_string()).into_any();
            }
        }
        let _ = config_now;
        view! {
            <Router>
                <Routes fallback=|| view! { <NotFound /> }>
                    <ParentRoute path=path!("/") view=RootLayout>
                        <Route path=path!("") view=HomeScreen />
                        <Route path=path!("conversations") view=HomeScreen />
                        <Route path=path!("conversations/:conversationId") view=ConversationScreen />
                        <Route path=path!("conversations/:conversationId/panel") view=NotFound />
                        <Route path=path!("launch") view=NotFound />
                        <Route path=path!("customize") view=NotFound />
                        <Route path=path!("skills") view=NotFound />
                        <Route path=path!("plugins") view=NotFound />
                        <Route path=path!("apps") view=NotFound />
                        <Route path=path!("extensions/:extensionName/*rest") view=NotFound />
                        <Route path=path!("mcp") view=NotFound />
                        <Route path=path!("settings") view=NotFound />
                        <Route path=path!("settings/llm") view=NotFound />
                        <Route path=path!("settings/meta-llm") view=NotFound />
                        <Route path=path!("settings/agent") view=NotFound />
                        <Route path=path!("settings/agents") view=NotFound />
                        <Route path=path!("settings/condenser") view=NotFound />
                        <Route path=path!("settings/agent-context") view=NotFound />
                        <Route path=path!("settings/verification") view=NotFound />
                        <Route path=path!("settings/app") view=NotFound />
                        <Route path=path!("settings/secrets") view=NotFound />
                        <Route path=path!("oauth/device/verify") view=NotFound />
                        <Route path=path!("automations") view=NotFound />
                        <Route path=path!("automations/git-sync") view=NotFound />
                        <Route path=path!("automations/templates") view=NotFound />
                        <Route path=path!("automations/new/:automationId") view=NotFound />
                        <Route path=path!("automations/:automationId") view=NotFound />
                        <Route path=path!("*any") view=NotFound />
                    </ParentRoute>
                </Routes>
            </Router>
        }
        .into_any()
    };

    view! {
        <div data-agent-server-ui="" data-color-scheme="dark">
            <div class="dark min-h-screen text-foreground" data-theme="dark">
                <div data-color-theme=crate::themes::active_color_theme>
                    {body}
                    <Toaster />
                    <div id="modal-portal-exit"></div>
                </div>
            </div>
        </div>
    }
}



