//! Port of `src/manifests/automation-interface.ts` (accessors over the
//! admitted interface manifest exported from `@openhands/extensions`).

use std::sync::OnceLock;

use serde_json::Value;

pub const LIST_ROUTE: &str = "/automations";
pub const SETUP_ROUTE: &str = "/automations/new/:automationId";
pub const DETAIL_ROUTE: &str = "/automations/:automationId";
pub const TEMPLATES_ROUTE: &str = "/automations/templates";

pub const AUTOMATION_FILE_FORMAT_DOCS_URL: &str =
    "https://docs.openhands.dev/openhands/usage/agent-canvas/managing-automations#exported-file-format";

fn admitted() -> Option<&'static Value> {
    static M: OnceLock<Option<Value>> = OnceLock::new();
    M.get_or_init(|| {
        let v: Value = serde_json::from_str(include_str!("../../../openhands-types/data/automation-interface.json")).ok()?;
        (!v.is_null()).then_some(v)
    })
    .as_ref()
}

pub fn automation_catalog() -> &'static Value {
    static C: OnceLock<Value> = OnceLock::new();
    C.get_or_init(|| serde_json::from_str(include_str!("../../../openhands-types/data/automation-catalog.json")).unwrap())
}

pub fn has_automation_interface() -> bool {
    admitted().is_some()
}

pub fn manifest() -> &'static Value {
    admitted().expect("No automation interface manifest is admitted, so this surface should not have rendered.")
}

fn substitute(route: &str, id: &str) -> String {
    route.replace(":automationId", &String::from(js_sys::encode_uri_component(id)))
}

pub fn automation_list_path() -> String {
    LIST_ROUTE.into()
}
pub fn automation_setup_path(id: &str) -> String {
    substitute(SETUP_ROUTE, id)
}
pub fn automation_detail_path(id: &str) -> String {
    substitute(DETAIL_ROUTE, id)
}
pub fn automation_templates_path() -> String {
    TEMPLATES_ROUTE.into()
}

pub fn is_automations_route(path: &str) -> bool {
    path == LIST_ROUTE || path.starts_with(&format!("{LIST_ROUTE}/"))
}

pub fn get_automation_endpoint(name: &str) -> String {
    manifest()["endpoints"][name].as_str().unwrap_or("").to_string()
}

pub struct InterfaceCopy {
    pub sidebar_label: String,
    pub command_menu_title: String,
    pub command_menu_description: String,
    pub command_menu_keywords: String,
    pub list_title: String,
    pub list_subtitle: String,
    pub detail_back_label: String,
    pub edit_title: String,
}

pub fn get_interface_copy() -> InterfaceCopy {
    let m = manifest();
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    InterfaceCopy {
        sidebar_label: s(&m["navigation"]["sidebar"]["label"]),
        command_menu_title: s(&m["navigation"]["commandMenu"]["title"]),
        command_menu_description: s(&m["navigation"]["commandMenu"]["description"]),
        command_menu_keywords: s(&m["navigation"]["commandMenu"]["keywords"]),
        list_title: s(&m["pages"]["list"]["title"]),
        list_subtitle: s(&m["pages"]["list"]["subtitle"]),
        detail_back_label: s(&m["pages"]["detail"]["backLabel"]),
        edit_title: s(&m["pages"]["edit"]["title"]),
    }
}
