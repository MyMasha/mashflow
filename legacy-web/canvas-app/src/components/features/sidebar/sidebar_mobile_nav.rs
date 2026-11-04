//! Port of `sidebar-mobile-nav-context.tsx`.

use leptos::prelude::*;

#[derive(Clone, Copy)]
pub struct SidebarMobileNav {
    pub is_open: RwSignal<bool>,
}

impl SidebarMobileNav {
    pub fn open(&self) {
        self.is_open.set(true);
    }
    pub fn close(&self) {
        self.is_open.set(false);
    }
    pub fn toggle(&self) {
        self.is_open.update(|open| *open = !*open);
    }
}

#[component]
pub fn SidebarMobileNavProvider(children: Children) -> impl IntoView {
    provide_context(SidebarMobileNav {
        is_open: RwSignal::new(false),
    });
    children()
}

/// `useSidebarMobileNav()`.
pub fn use_sidebar_mobile_nav() -> SidebarMobileNav {
    use_context::<SidebarMobileNav>().expect("SidebarMobileNavProvider is mounted")
}
