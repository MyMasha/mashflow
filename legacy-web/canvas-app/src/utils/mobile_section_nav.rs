//! Port of `src/utils/mobile-section-nav.ts`.

pub const SETTINGS_PREFIX: &str = "/settings";
pub const CUSTOMIZE_HUB: &str = "/customize";
pub const EXTENSIONS_DETAIL_PATHS: [&str; 3] = ["/skills", "/mcp", "/plugins"];
pub const APPS_MANAGEMENT_PATH: &str = "/apps";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MobileTopBarMode {
    Menu,
    Back,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MobileTopBarState {
    pub mode: MobileTopBarMode,
    pub back_to: Option<String>,
    pub back_label_key: Option<&'static str>,
}

pub fn is_extensions_section_path(pathname: &str) -> bool {
    pathname == CUSTOMIZE_HUB
        || pathname == APPS_MANAGEMENT_PATH
        || EXTENSIONS_DETAIL_PATHS
            .iter()
            .any(|path| pathname == *path || pathname.starts_with(&format!("{path}/")))
}

pub fn get_mobile_top_bar_state(pathname: &str) -> MobileTopBarState {
    if pathname == SETTINGS_PREFIX {
        return MobileTopBarState {
            mode: MobileTopBarMode::Menu,
            back_to: None,
            back_label_key: None,
        };
    }
    if pathname.starts_with(&format!("{SETTINGS_PREFIX}/")) && pathname.len() > SETTINGS_PREFIX.len() {
        return MobileTopBarState {
            mode: MobileTopBarMode::Back,
            back_to: Some(SETTINGS_PREFIX.to_string()),
            back_label_key: Some("SETTINGS$TITLE"),
        };
    }
    if pathname == CUSTOMIZE_HUB {
        return MobileTopBarState {
            mode: MobileTopBarMode::Menu,
            back_to: None,
            back_label_key: None,
        };
    }
    if pathname == APPS_MANAGEMENT_PATH
        || EXTENSIONS_DETAIL_PATHS
            .iter()
            .any(|path| pathname == *path || pathname.starts_with(&format!("{path}/")))
    {
        return MobileTopBarState {
            mode: MobileTopBarMode::Back,
            back_to: Some(CUSTOMIZE_HUB.to_string()),
            back_label_key: Some("NAV$CUSTOMIZE"),
        };
    }
    MobileTopBarState {
        mode: MobileTopBarMode::Menu,
        back_to: None,
        back_label_key: None,
    }
}
