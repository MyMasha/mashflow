//! Port of `components/shared/buttons/openhands-logo-button.tsx`.

use leptos::prelude::*;

use crate::components::shared::navigation_link::NavigationLink;
use crate::i18n::t;
use crate::icons::{SvgProps, BRAND_OPENHANDS_LOGO};

const DEFAULT_LOGO_WIDTH: i32 = 46;
const DEFAULT_LOGO_HEIGHT: i32 = 30;

#[component]
pub fn OpenHandsLogoButton(
    #[prop(optional, into)] class: String,
    #[prop(optional, into)] logo_class: String,
    #[prop(default = DEFAULT_LOGO_WIDTH)] logo_width: i32,
    #[prop(default = DEFAULT_LOGO_HEIGHT)] logo_height: i32,
) -> impl IntoView {
    let aria_label = t("BRANDING$OPENHANDS_LOGO");
    let logo_class = crate::cn!(
        "shrink-0 text-contrast [&_path[fill=white]]:fill-current",
        logo_class
    );
    view! {
        <NavigationLink
            to="/conversations"
            class=class
            aria_label=aria_label
        >
            {BRAND_OPENHANDS_LOGO.view_with(SvgProps {
                class: logo_class,
                width: Some(logo_width.to_string()),
                height: Some(logo_height.to_string()),
                ..Default::default()
            })}
        </NavigationLink>
    }
}
